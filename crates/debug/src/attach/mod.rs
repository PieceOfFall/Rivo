//! Attach only to a JVM the project owner has already configured for local
//! debugging. The caller supplies one PID, never a host or an arbitrary port.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod unsupported;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
use unsupported as platform;

use crate::{Manager, vm::Sources};
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use rivo_java::Index;
use rivo_jdwp::Connection;
use serde_json::{Value, json};
use std::{path::Path, sync::Arc};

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
            let port = platform::endpoint(&project, pid)?;
            let db = index.snapshot(&setup)?;
            let sources = Sources::build(&project, &db, &setup)?;
            setup.check()?;
            ensure!(
                platform::endpoint(&project, pid)? == port,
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

#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
pub(super) fn format_pid(pid: u32) -> String {
    let mut label = pid.to_string();
    for i in (1..label.len()).rev().skip(2).step_by(3) {
        label.insert(i, ',');
    }
    label
}

#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
pub(super) fn is_java_executable(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            if cfg!(windows) {
                name.eq_ignore_ascii_case("java.exe")
            } else {
                name == "java"
            }
        })
}

#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(dead_code))]
pub(super) fn parse_jdwp_port<'a>(args: impl IntoIterator<Item = &'a str>) -> Result<u16> {
    let options = args
        .into_iter()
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
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_pids_and_validates_jdwp_loopback_arguments() -> Result<()> {
        assert_eq!(format_pid(42), "42");
        assert_eq!(format_pid(2_147_483_647), "2,147,483,647");
        assert!(is_java_executable(Path::new("/usr/lib/jvm/bin/java")));
        assert!(!is_java_executable(Path::new("/usr/lib/jvm/bin/javac")));

        assert_eq!(
            parse_jdwp_port([
                "java",
                "-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=127.0.0.1:5005",
                "Main",
            ])?,
            5005
        );
        assert_eq!(
            parse_jdwp_port([
                "java",
                "-Xrunjdwp:transport=dt_socket,server=y,address=localhost:6006"
            ])?,
            6006
        );
        assert!(
            parse_jdwp_port([
                "java",
                "-agentlib:jdwp=transport=dt_socket,server=n,address=5005"
            ])
            .is_err()
        );
        assert!(
            parse_jdwp_port([
                "java",
                "-agentlib:jdwp=transport=dt_socket,server=y,address=0"
            ])
            .is_err()
        );
        assert!(
            parse_jdwp_port([
                "java",
                "-agentlib:jdwp=transport=dt_socket,server=y,address=*:5005"
            ])
            .is_err()
        );
        Ok(())
    }
}
