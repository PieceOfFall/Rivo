//! Linux /proc-based local JVM ownership and JDWP loopback socket checks.
use super::{format_pid, is_java_executable, parse_jdwp_port};
use anyhow::{Context, Result, ensure};
use rivo_core::Project;
use std::{
    fs,
    io::{BufRead, Read},
    os::unix::fs::MetadataExt,
    path::PathBuf,
};

pub(super) fn endpoint(project: &Project, pid: u32) -> Result<u16> {
    let root = PathBuf::from(format!("/proc/{pid}"));
    let uid = fs::metadata("/proc/self")?.uid();
    let metadata = root.metadata();
    if matches!(&metadata, Err(error) if error.kind() == std::io::ErrorKind::NotFound) {
        anyhow::bail!(
            "No running process with PID {} was found on the local machine.",
            format_pid(pid)
        );
    }
    ensure!(
        metadata.is_ok_and(|m| m.uid() == uid),
        "Select a running JVM owned by this user"
    );
    ensure!(
        fs::read_link(root.join("cwd"))?.starts_with(project.root()),
        "The target working directory is outside this project"
    );
    let executable = fs::read_link(root.join("exe"))?;
    ensure!(
        is_java_executable(&executable),
        "The selected process is not a java executable"
    );
    let mut argv = vec![];
    fs::File::open(root.join("cmdline"))?
        .take(1024 * 1024)
        .read_to_end(&mut argv)?;
    let port = parse_jdwp_port(
        argv.split(|&b| b == 0)
            .filter_map(|a| std::str::from_utf8(a).ok()),
    )?;

    // Match the declared socket to an open descriptor of this exact process.
    // A command-line argument alone does not establish endpoint ownership.
    let mut listener = None;
    for (file, ip) in [
        ("tcp", "0100007F"),
        ("tcp6", "0000000000000000FFFF00000100007F"),
    ] {
        let address = format!("{ip}:{port:04X}");
        let table = match fs::File::open(root.join("net").join(file)) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        for line in std::io::BufReader::new(table).lines().take(100_000) {
            let line = line?;
            let mut columns = line.split_whitespace();
            if columns.nth(1) == Some(&address) && columns.nth(1) == Some("0A") {
                if let Some(inode) = columns.nth(5) {
                    listener = Some(format!("socket:[{inode}]"));
                }
                break;
            }
        }
    }
    let listener = listener.context("The selected JVM has no matching loopback listener")?;
    let owns = fs::read_dir(root.join("fd"))?
        .take(65536)
        .filter_map(Result::ok)
        .any(|e| fs::read_link(e.path()).is_ok_and(|link| link.as_os_str() == listener.as_str()));
    ensure!(
        owns,
        "The selected JVM does not own the declared debugger endpoint"
    );
    Ok(port)
}
