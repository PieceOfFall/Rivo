//! Live sessions for the server. The wait deadline is separate from process
//! cancellation so an agent can attach to a still-running process after a timeout.
use crate::{ProcessGroup, prepare};
use anyhow::{Context, Result, bail, ensure};
use rivo_core::{CancellationToken, Project};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::watch,
};

const LOG_LIMIT: usize = 64 * 1024 * 1024;
const MAX_ACTIVE: usize = 16;
const MAX_SESSIONS: usize = 64;

#[derive(Default)]
pub struct Supervisor {
    sessions: Mutex<VecDeque<Session>>,
}
#[derive(Clone)]
pub struct Session {
    pub id: String,
    pub path: PathBuf,
    pub pid: u32,
    done: watch::Receiver<Option<i32>>,
    stop: CancellationToken,
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        if let Ok(runs) = self.sessions.get_mut() {
            for run in runs {
                run.stop();
            }
        }
    }
}

impl Supervisor {
    pub fn list(&self) -> Vec<Session> {
        self.sessions.lock().unwrap().iter().cloned().collect()
    }
    pub fn lookup(&self, id: &str) -> Result<Session> {
        self.sessions
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|run| run.id == id)
            .cloned()
            .context("Unknown run session")
    }
    pub fn owns_output(&self, path: &Path) -> bool {
        self.sessions.lock().unwrap().iter().any(|s| s.path == path)
    }
    pub fn start(&self, p: &Project, name: &str, mut cmd: Command) -> Result<Session> {
        let mut runs = self.sessions.lock().unwrap();
        ensure!(
            runs.iter().filter(|s| s.code().is_none()).count() < MAX_ACTIVE,
            "Too many live project processes"
        );
        if runs.len() >= MAX_SESSIONS
            && let Some(index) = runs.iter().position(|s| s.code().is_some())
        {
            runs.remove(index);
        }
        let logs = p.cache_dir()?.join("runs");
        std::fs::create_dir_all(&logs)?;
        let log = tempfile::Builder::new()
            .prefix("run-")
            .suffix(".log")
            .tempfile_in(logs)?;
        prepare(&mut cmd);
        let (mut child, stdout, stderr) = crate::merged(cmd)?;
        let pid = child.id().context("Missing process id")?;
        let mut group = ProcessGroup::new(Some(pid));
        let (file, path) = log.keep()?;
        let (tx, done) = watch::channel(None);
        let stop = CancellationToken::new();
        let abort = stop.clone();
        let id = if runs.iter().any(|s| s.id == name && s.code().is_none()) {
            format!("{name}#{pid}")
        } else {
            name.to_string()
        };
        let item = Session {
            id,
            path,
            pid,
            done,
            stop,
        };
        runs.push_back(item.clone());
        tokio::spawn(async move {
            let file = tokio::sync::Mutex::new(Log {
                file: tokio::fs::File::from_std(file),
                total: 0,
            });
            let exited = tokio::select! {
                result=async {tokio::try_join!(child.wait(),drain(stdout,&file),drain(stderr,&file))}=>Some(result),
                _=abort.cancelled()=>None
            };
            let code = match exited {
                Some(Ok((status, _, _))) => {
                    group.disarm();
                    status.code().unwrap_or(-1)
                }
                other => {
                    if let Some(Err(err)) = other {
                        eprintln!("Process capture failed: {err}");
                    }
                    group.terminate();
                    let _ = child.kill().await;
                    -1
                }
            };
            tx.send_replace(Some(code));
        });
        Ok(item)
    }
}

impl Session {
    pub fn code(&self) -> Option<i32> {
        *self.done.borrow()
    }
    pub fn stop(&self) {
        self.stop.cancel();
    }
    pub async fn wait(
        &self,
        duration: Duration,
        cancel: &CancellationToken,
    ) -> Result<Option<i32>> {
        let mut done = self.done.clone();
        tokio::select! {
            biased;
            _=cancel.cancelled()=>{self.stop();bail!("Request cancelled");}
            status=done.wait_for(|s|s.is_some())=>Ok(*status.context("Process supervisor closed")?),
            _=tokio::time::sleep(duration)=>Ok(self.code())
        }
    }
    pub async fn preview(&self, max_chars: usize) -> Result<String> {
        let mut buf = vec![];
        let file = tokio::fs::File::open(&self.path).await?;
        file.take(max_chars.min(2 * 1024 * 1024) as u64 * 4 + 4)
            .read_to_end(&mut buf)
            .await?;
        let mut text = String::from_utf8_lossy(&buf).to_string();
        if let Some((cut, _)) = text.char_indices().nth(max_chars) {
            text.truncate(cut);
            text.push_str("<truncated>");
        }
        Ok(text)
    }
}
struct Log {
    file: tokio::fs::File,
    total: usize,
}
async fn drain(
    mut pipe: impl AsyncRead + Unpin,
    shared: &tokio::sync::Mutex<Log>,
) -> std::io::Result<()> {
    let mut buf = [0u8; 8192];
    loop {
        let n = pipe.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        let mut log = shared.lock().await;
        if log.total > LOG_LIMIT {
            continue;
        }
        let count = (LOG_LIMIT - log.total).min(n);
        log.file.write_all(&buf[..count]).await?;
        log.total += n;
        if count < n {
            log.file
                .write_all(b"\n<truncated: 64 MiB log limit>\n")
                .await?;
        }
        log.file.flush().await?;
    }
}
