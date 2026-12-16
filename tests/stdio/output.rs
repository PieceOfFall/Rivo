//! A consumer that has enough input (for example head) closes its end
//! of the pipe. No protocol or diagnostic messages belong on stdout.
use anyhow::Result;
use std::{
    io::Read,
    process::{Command, Stdio},
};

#[test]
fn closing_the_cli_output_pipe_is_a_normal_exit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_rivo"))
        .arg("--root")
        .arg(dir.path())
        .args(["--enhanced", "--profile", "autonomous", "tools"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut reader = child.stdout.take().unwrap();
    let mut first = [0u8; 1];
    reader.read_exact(&mut first)?;
    assert_eq!(first[0], b'[');
    drop(reader);
    let output = child.wait_with_output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty(), "{:?}", output.stderr);
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn a_failed_output_device_still_fails_without_panicking() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let sink = std::fs::OpenOptions::new().write(true).open("/dev/full")?;
    let output = Command::new(env!("CARGO_BIN_EXE_rivo"))
        .arg("--root")
        .arg(dir.path())
        .arg("tools")
        .stdout(sink)
        .stderr(Stdio::piped())
        .output()?;
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(!error.is_empty() && !error.contains("panicked"), "{error}");
    Ok(())
}
