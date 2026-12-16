//! Bounded subprocess execution. No implicit shell or inherited MCP input.
use anyhow::{Context, Result, bail, ensure};
use rivo_core::Budget;
use std::process::Stdio;
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, ChildStderr, ChildStdout, Command},
};

#[derive(Debug, Default)]
pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub code: Option<i32>,
    pub timed_out: bool,
    pub truncated: bool,
}
impl Output {
    pub fn text(&self) -> String {
        let mut text = String::from_utf8_lossy(&self.stdout).into_owned();
        if !self.stderr.is_empty() {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&String::from_utf8_lossy(&self.stderr));
        }
        if self.truncated {
            text.push_str("\n<<<...content truncated...>>>")
        }
        text
    }
    pub fn success(&self) -> bool {
        !self.timed_out && self.code == Some(0)
    }
    pub fn checked(self) -> Result<Vec<u8>> {
        ensure!(!self.timed_out, "Process timed out");
        ensure!(
            self.success(),
            "Process failed ({:?}): {}",
            self.code,
            String::from_utf8_lossy(&self.stderr)
        );
        ensure!(!self.truncated, "Process output exceeded size limit");
        Ok(self.stdout)
    }
}

mod arguments;
pub use arguments::{idea_terminal, literal_arguments, terminal};

pub fn prepare(command: &mut Command) {
    command.stdin(Stdio::null()).kill_on_drop(true);
    // Server credentials must not be passed to a launched project.
    for key in std::env::vars_os().map(|(key, _)| key) {
        if key.to_string_lossy().starts_with("RIVO_") {
            command.env_remove(key);
        }
    }
    #[cfg(unix)]
    command.process_group(0);
}

/// While armed the guard only owns the new child's process group.
pub struct ProcessGroup(Option<u32>);
impl ProcessGroup {
    pub fn new(id: Option<u32>) -> Self {
        Self(id)
    }
    pub fn disarm(&mut self) {
        self.0 = None
    }
    pub fn terminate(&mut self) {
        #[cfg(unix)]
        if let Some(id) = self
            .0
            .take()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|&n| n > 1)
        {
            use nix::{
                errno::Errno,
                sys::signal::{Signal, killpg},
                unistd::Pid,
            };
            if let Err(e) = killpg(Pid::from_raw(id), Signal::SIGKILL)
                && e != Errno::ESRCH
            {
                eprintln!("Failed to stop project process group: {e}");
            }
        }
    }
}
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        self.terminate()
    }
}

async fn drain(
    mut reader: impl AsyncRead + Unpin,
    buf: &mut Vec<u8>,
    cap: usize,
) -> std::io::Result<bool> {
    let mut block = [0u8; 8192];
    let mut truncated = false;
    loop {
        let n = reader.read(&mut block).await?;
        if n == 0 {
            return Ok(truncated);
        }
        let count = n.min(cap.saturating_sub(buf.len()));
        buf.extend_from_slice(&block[..count]);
        truncated |= count < n;
    }
}

/// Always drain both pipes even after reaching the retention limit, otherwise a
/// compiler with verbose output can block indefinitely on a full OS buffer.
pub async fn run(mut command: Command, budget: &Budget, cap: usize) -> Result<Output> {
    budget.check()?;
    prepare(&mut command);
    let (child, stdout, stderr) = separate(command)?;
    collect(child, stdout, stderr, budget, cap).await
}

fn separate(mut command: Command) -> Result<(Child, ChildStdout, ChildStderr)> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Failed to launch {:?}", command.as_std().get_program()))?;
    let stdout = child.stdout.take().context("Missing stdout")?;
    let stderr = child.stderr.take().context("Missing stderr")?;
    Ok((child, stdout, stderr))
}

/// Route both file descriptors to a single kernel pipe, so a terminal sees
/// interleaved output in write order without synthetic line separators.
#[cfg(unix)]
fn merged(
    mut command: Command,
) -> Result<(Child, tokio::net::unix::pipe::Receiver, tokio::io::Empty)> {
    let (sender, receiver) = tokio::net::unix::pipe::pipe()?;
    let fd = sender.into_blocking_fd()?;
    let child = command
        .stdout(Stdio::from(fd.try_clone()?))
        .stderr(Stdio::from(fd))
        .spawn()
        .with_context(|| format!("Failed to launch {:?}", command.as_std().get_program()))?;
    // The command owns both parent-side writers until dropped here.
    Ok((child, receiver, tokio::io::empty()))
}

#[cfg(not(unix))]
use separate as merged;

pub async fn run_merged(mut command: Command, budget: &Budget, cap: usize) -> Result<Output> {
    budget.check()?;
    prepare(&mut command);
    let (child, stdout, stderr) = merged(command)?;
    collect(child, stdout, stderr, budget, cap).await
}

async fn collect(
    mut child: Child,
    stdout: impl AsyncRead + Unpin,
    stderr: impl AsyncRead + Unpin,
    budget: &Budget,
    cap: usize,
) -> Result<Output> {
    let mut group = ProcessGroup::new(child.id());
    let mut out = Output::default();
    let status = tokio::select! {
        result=async {tokio::try_join!(child.wait(),drain(stdout,&mut out.stdout,cap),drain(stderr,&mut out.stderr,cap))}=>Some(result?),
        _=budget.cancel.cancelled()=>None,
        _=tokio::time::sleep(budget.remaining())=>None,
    };
    match status {
        Some((exit, a, b)) => {
            group.disarm();
            out.code = exit.code();
            out.truncated = a || b;
        }
        None => {
            group.terminate();
            if child.id().is_some() {
                child.kill().await?;
            }
            if budget.cancel.is_cancelled() {
                bail!("Request cancelled")
            }
            out.timed_out = true;
        }
    }
    Ok(out)
}
mod supervisor;
pub use supervisor::{Session, Supervisor};
