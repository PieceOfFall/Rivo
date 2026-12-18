//! Only a project-owned local test process, explicitly started with JDWP.
#![cfg(any(target_os = "linux", target_os = "macos"))]
use anyhow::{Result, ensure};
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::{fs, net::TcpListener, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
};

#[tokio::test]
async fn attach_by_specific_pid_and_detach_without_killing_target() -> Result<()> {
    if rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let source = "src/demo/Trial.java";
    let project = dir.path();
    fs::create_dir_all(project.join("src/demo"))?;
    fs::write(
        project.join(source),
        include_str!("../../../../tests/fixtures/jvm/Trial.java"),
    )?;
    let javac = rivo_toolchain::commands::java_tool("javac");
    ensure!(
        Command::new(javac)
            .current_dir(project)
            .args(["-g", "-d", ".", source])
            .status()
            .await?
            .success(),
        "javac failed"
    );
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let args =
        format!("-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=127.0.0.1:{port}");
    let mut child = Command::new(rivo_toolchain::commands::java_tool("java"))
        .current_dir(project)
        .args([&args, "-cp", ".", "demo.Trial"])
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut text = String::new();
    tokio::time::timeout(Duration::from_secs(10), output.read_line(&mut text)).await??;
    assert!(text.contains("Listening"), "{text}");
    let pid = child.id().unwrap();
    let cfg = Config {
        profile: Profile::Development,
        ..Default::default()
    };
    let other = tempfile::tempdir()?;
    let outside = Engine::new(&[other.path().into()], cfg.clone())?;
    assert!(
        outside
            .call(
                "xdebug_attach_to_process",
                json!({"pid":pid}),
                Default::default()
            )
            .await
            .is_err()
    );
    let e = Engine::new(&[project.into()], cfg)?;
    let wrong = e
        .call(
            "xdebug_attach_to_process",
            json!({"pid":pid,"debuggerKind":"unknown"}),
            Default::default(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        wrong.to_string(),
        "debuggerKind 'unknown' did not match any available debugger. Available: [Java Debugger]"
    );
    e.call(
        "xdebug_set_breakpoints",
        json!({"breakpoints":[{"line":4,"filePath":source,"temporary":true}]}),
        Default::default(),
    )
    .await?;
    let attached = e
        .call(
            "xdebug_attach_to_process",
            json!({"pid":pid,"debuggerKind":"java","timeout":15000}),
            Default::default(),
        )
        .await?;
    assert_eq!(attached["outcome"], "attached");
    assert_eq!(attached["debuggerName"], "Java Debugger");
    assert_eq!(attached["pid"], pid);
    assert_eq!(attached["name"], format!("localhost:{port}"));
    let paused = e
        .call(
            "xdebug_control_session",
            json!({"action":"WAIT_FOR_PAUSE","timeout":5000}),
            Default::default(),
        )
        .await?;
    assert_eq!(paused["newPosition"]["line"], 4, "{paused}");
    assert_eq!(paused["frameValues"], "└─ n = 0\n");
    let stop = e
        .call(
            "xdebug_control_session",
            json!({"action":"STOP"}),
            Default::default(),
        )
        .await?;
    assert_eq!(stop["status"], "stopped");
    assert!(
        tokio::time::timeout(Duration::from_secs(8), child.wait())
            .await??
            .success()
    );
    output.read_to_string(&mut text).await?;
    // Detach reopens the JDWP listener. HotSpot announces the exact same
    // endpoint on stdout. On Java 8, println can release the output lock
    // between the number and its newline, interleaving a complete banner.
    let banner = format!("Listening for transport dt_socket at address: {port}\n");
    assert!(text.starts_with(&banner), "{text}");
    assert!(text.matches(&banner).count() <= 2, "{text}");
    assert_eq!(text.replace(&banner, ""), "0\n2\n4\n6\n", "{text}");
    Ok(())
}

#[tokio::test]
async fn a_missing_process_reports_the_requested_pid_without_opening_a_session() -> Result<()> {
    let root = tempfile::tempdir()?;
    let engine = Engine::new(
        &[root.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let error = engine
        .call(
            "xdebug_attach_to_process",
            json!({"pid":i32::MAX, "timeout":1000}),
            Default::default(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "No running process with PID 2,147,483,647 was found on the local machine."
    );
    let status = engine
        .call("xdebug_get_debugger_status", json!({}), Default::default())
        .await?;
    assert_eq!(status, json!({"sessions":[]}));
    Ok(())
}
