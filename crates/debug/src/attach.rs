//! Attach only to a JVM the project owner has already configured for local
//! debugging. The caller supplies one PID, never a host or an arbitrary port.
use crate::{Manager, vm::Sources};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::Index;
use rivo_jdwp::Connection;
use serde_json::{Value, json};
use std::sync::Arc;

impl Manager {
    pub async fn attach(
        &self,
        index: Arc<Index>,
        pid: u32,
        kind: Option<&str>,
        budget: &Budget,
    ) -> Result<Value> {
        ensure!(
            pid > 1 && pid != std::process::id(),
            "Provide a running JVM process ID"
        );
        if let Some(name) = kind.map(str::trim).filter(|s| !s.is_empty()) {
            ensure!(
                "java debugger".contains(&name.to_ascii_lowercase()),
                "debuggerKind '{name}' did not match any available debugger. Available: [Java Debugger]"
            );
        }
        let project = self.project.clone();
        let setup = budget.clone();
        let work = tokio::task::spawn_blocking(move || {
            let port = endpoint(&project, pid)?;
            let db = index.snapshot(&setup)?;
            let sources = Sources::build(&project, &db, &setup)?;
            setup.check()?;
            ensure!(
                endpoint(&project, pid)? == port,
                "Debug target changed during attachment"
            );
            let socket = std::net::TcpStream::connect_timeout(
                &([127, 0, 0, 1], port).into(),
                setup.remaining(),
            )?;
            let wire = Connection::handshake(socket)?;
            Ok::<_, anyhow::Error>((wire, sources, port))
        });
        let (wire, sources, port) = tokio::select! {
            result=work=>result??,
            _=budget.cancel.cancelled()=>anyhow::bail!("Request cancelled"),
            _=tokio::time::sleep(budget.remaining())=>anyhow::bail!("Debug attach timeout"),
        };
        budget.check()?;
        let name = format!("localhost:{port}");
        let session = self.connect(wire, sources, name.clone(), Some(name.clone()), None)?;
        Ok(
            json!({"outcome":"attached","pid":pid,"executable":"java","availableDebuggers":["Java Debugger"],"debuggerName":"Java Debugger","sessionId":session.id,"name":name,"state":session.status()["state"],"breakpointsMuted":false}),
        )
    }
}

#[cfg(target_os = "linux")]
fn endpoint(project: &Project, pid: u32) -> Result<u16> {
    use anyhow::Context;
    use std::{fs, io::Read, os::unix::fs::MetadataExt, path::PathBuf};

    let root = PathBuf::from(format!("/proc/{pid}"));
    let uid = fs::metadata("/proc/self")?.uid();
    let metadata = root.metadata();
    if matches!(&metadata, Err(error) if error.kind() == std::io::ErrorKind::NotFound) {
        let mut label = pid.to_string();
        for i in (1..label.len()).rev().skip(2).step_by(3) {
            label.insert(i, ',');
        }
        anyhow::bail!("No running process with PID {label} was found on the local machine.");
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
        executable.file_name().is_some_and(|n| n == "java"),
        "The selected process is not a java executable"
    );
    let mut argv = vec![];
    fs::File::open(root.join("cmdline"))?
        .take(1024 * 1024)
        .read_to_end(&mut argv)?;
    let options = argv
        .split(|&b| b == 0)
        .filter_map(|a| std::str::from_utf8(a).ok())
        .find_map(|arg| {
            arg.strip_prefix("-agentlib:jdwp=")
                .or_else(|| arg.strip_prefix("-Xrunjdwp:"))
        })
        .context("This JVM has no explicitly configured JDWP listener")?;
    let option = |key: &str| {
        options
            .split(',')
            .find_map(|s| s.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v))
    };
    ensure!(
        option("server") == Some("y") && option("transport") == Some("dt_socket"),
        "Use a JVM with a loopback JDWP socket"
    );
    let address = option("address").context("Missing JDWP address")?;
    let port = address
        .strip_prefix("127.0.0.1:")
        .or_else(|| address.strip_prefix("localhost:"))
        .unwrap_or(address);
    let port: u16 = port
        .parse()
        .context("A local JDWP endpoint with an explicit port is required")?;
    ensure!(port != 0, "The JDWP listener must declare a fixed port");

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
        use std::io::BufRead;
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

#[cfg(not(target_os = "linux"))]
fn endpoint(_project: &Project, _pid: u32) -> Result<u16> {
    anyhow::bail!(
        "Local PID ownership checks are currently available on Linux only. Use xdebug_start_debugger_session to launch a project instead."
    )
}
