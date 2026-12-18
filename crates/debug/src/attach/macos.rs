//! macOS local JVM ownership and JDWP loopback socket checks without `unsafe`.
//! Uses signed Apple system utilities at fixed absolute paths (`/bin/ps` and
//! `/usr/sbin/lsof`) without a shell and with bounded output reads.
use super::{format_pid, is_java_executable, parse_jdwp_port};
use anyhow::{Context, Result, ensure};
use rivo_core::Project;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MAX_PROBE_BYTES: u64 = 2 * 1024 * 1024;

fn run_probe(program: &str, args: &[&str]) -> Result<Option<String>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("Failed to run {program}"))?;
    let mut stdout = Vec::new();
    if let Some(out) = child.stdout.take() {
        out.take(MAX_PROBE_BYTES).read_to_end(&mut stdout)?;
    }
    let status = child.wait()?;
    if !status.success() && stdout.is_empty() {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&stdout).into_owned()))
}

#[derive(Debug, PartialEq, Eq)]
struct PsEntry {
    pid: u32,
    uid: u32,
    comm: String,
}

fn parse_ps_table(text: &str) -> Vec<PsEntry> {
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim_start();
            let (pid_str, rest) = trimmed.split_once(char::is_whitespace)?;
            let rest = rest.trim_start();
            let (uid_str, comm) = rest.split_once(char::is_whitespace)?;
            Some(PsEntry {
                pid: pid_str.parse().ok()?,
                uid: uid_str.parse().ok()?,
                comm: comm.trim().to_owned(),
            })
        })
        .collect()
}

fn parse_lsof_cwd(text: &str, expected_pid: u32, expected_uid: u32) -> Option<PathBuf> {
    let mut current_pid = None;
    let mut current_uid = None;
    let mut in_cwd = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix('p') {
            current_pid = rest.parse::<u32>().ok();
            current_uid = None;
            in_cwd = false;
        } else if let Some(rest) = line.strip_prefix('u') {
            current_uid = rest.parse::<u32>().ok();
        } else if let Some(rest) = line.strip_prefix('f') {
            in_cwd = rest == "cwd";
        } else if let Some(rest) = line.strip_prefix('n')
            && in_cwd
            && current_pid == Some(expected_pid)
            && current_uid == Some(expected_uid)
        {
            return Some(PathBuf::from(rest));
        }
    }
    None
}

fn owns_loopback_listener(text: &str, expected_pid: u32, expected_uid: u32, port: u16) -> bool {
    let ipv4 = format!("127.0.0.1:{port}");
    let ipv6_mapped = format!("[::ffff:127.0.0.1]:{port}");
    let ipv6 = format!("[::1]:{port}");
    let mut current_pid = None;
    let mut current_uid = None;
    let mut numeric_fd = false;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix('p') {
            current_pid = rest.parse::<u32>().ok();
            current_uid = None;
            numeric_fd = false;
        } else if let Some(rest) = line.strip_prefix('u') {
            current_uid = rest.parse::<u32>().ok();
        } else if let Some(rest) = line.strip_prefix('f') {
            numeric_fd = !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit());
        } else if let Some(rest) = line.strip_prefix('n')
            && numeric_fd
            && current_pid == Some(expected_pid)
            && current_uid == Some(expected_uid)
            && (rest == ipv4 || rest == ipv6_mapped || rest == ipv6)
        {
            return true;
        }
    }
    false
}

pub(super) fn endpoint(project: &Project, pid: u32) -> Result<u16> {
    let self_pid = std::process::id().to_string();
    let self_uid: u32 = run_probe("/bin/ps", &["-p", &self_pid, "-o", "uid="])?
        .and_then(|s| s.trim().parse().ok())
        .context("Failed to determine current user ID")?;

    let pid_arg = pid.to_string();
    let entries = run_probe("/bin/ps", &["-p", &pid_arg, "-o", "pid=,uid=,comm="])?
        .map(|text| parse_ps_table(&text))
        .unwrap_or_default();
    let Some(target) = entries.into_iter().find(|e| e.pid == pid) else {
        anyhow::bail!(
            "No running process with PID {} was found on the local machine.",
            format_pid(pid)
        );
    };
    ensure!(
        target.uid == self_uid,
        "Select a running JVM owned by this user"
    );

    let cwd_text = run_probe(
        "/usr/sbin/lsof",
        &["-n", "-P", "-a", "-p", &pid_arg, "-d", "cwd", "-F", "pufn"],
    )?
    .context("The target working directory could not be verified")?;
    let cwd = parse_lsof_cwd(&cwd_text, pid, self_uid)
        .context("The target working directory could not be verified")?;
    let cwd = rivo_core::canonical_path(&cwd)?;
    ensure!(
        cwd.starts_with(project.root()),
        "The target working directory is outside this project"
    );

    ensure!(
        is_java_executable(Path::new(&target.comm)),
        "The selected process is not a java executable"
    );

    let args_text = run_probe("/bin/ps", &["-ww", "-p", &pid_arg, "-o", "args="])?
        .context("This JVM has no explicitly configured JDWP listener")?;
    let port = parse_jdwp_port(args_text.split_whitespace())?;

    // Confirm the target PID owns a loopback TCP listening socket on `port`.
    let net_text = run_probe(
        "/usr/sbin/lsof",
        &[
            "-n",
            "-P",
            "-a",
            "-p",
            &pid_arg,
            "-iTCP",
            "-sTCP:LISTEN",
            "-F",
            "pufn",
        ],
    )?
    .unwrap_or_default();
    ensure!(
        owns_loopback_listener(&net_text, pid, self_uid, port),
        "The selected JVM has no matching loopback listener"
    );
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ps_and_lsof_records_strictly() {
        let ps = "  501   501 /Library/Java/Home/bin/java\n 1000   501 /usr/bin/rivo\n";
        let rows = parse_ps_table(ps);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].pid, 501);
        assert_eq!(rows[0].uid, 501);
        assert_eq!(rows[0].comm, "/Library/Java/Home/bin/java");

        let cwd = "p501\nu501\nfcwd\nn/private/var/folders/demo with space\n";
        assert_eq!(
            parse_lsof_cwd(cwd, 501, 501),
            Some(PathBuf::from("/private/var/folders/demo with space"))
        );
        assert_eq!(parse_lsof_cwd(cwd, 501, 0), None);

        let net = "p501\nu501\nf4\nn127.0.0.1:54329\n";
        assert!(owns_loopback_listener(net, 501, 501, 54329));
        assert!(!owns_loopback_listener(net, 501, 501, 54330));
        assert!(!owns_loopback_listener(net, 501, 0, 54329));
        assert!(!owns_loopback_listener(
            "p501\nu501\nf4\nn*:54329\n",
            501,
            501,
            54329
        ));
        assert!(owns_loopback_listener(
            "p501\nu501\nf7\nn[::ffff:127.0.0.1]:54329\n",
            501,
            501,
            54329
        ));
    }
}
