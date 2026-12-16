//! A verified standalone Vineflower release is optional. If unavailable, use
//! javap's instruction listing with a clear label. Neither runs project code.
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, MAX_FILE_BYTES};
use rivo_toolchain::commands::{java_home, java_tool};
use tokio::process::Command;

pub(super) async fn java(bytes: Vec<u8>, budget: &Budget) -> Result<String> {
    ensure!(
        bytes.starts_with(&[0xca, 0xfe, 0xba, 0xbe]),
        "Invalid JVM class file"
    );
    java_home().context("Class inspection requires a JDK")?;
    let dir = tempfile::Builder::new().prefix("rivo-class-").tempdir()?;
    let input = dir.path().join("Source.class");
    tokio::fs::write(&input, bytes).await?;
    let decompiler =
        tokio::task::spawn_blocking(|| rivo_toolchain::artifacts::optional("vineflower")).await??;
    let mut cmd;
    let mut source = false;
    if let Some(jar) = decompiler
        && let Ok(host) = rivo_toolchain::jdk::host_command("java")
    {
        cmd = host;
        cmd.args([
            "-Xmx256m",
            "-XX:ActiveProcessorCount=2",
            "-Dfile.encoding=UTF-8",
            "-jar",
        ])
        .arg(jar)
        .arg("-s")
        .arg(&input);
        source = true;
    } else {
        cmd = Command::new(java_tool("javap"));
        cmd.args(["-J-Xmx192m", "-private", "-c", "-l", "-constants"])
            .arg(&input);
    }
    cmd.current_dir(dir.path()).env_remove("CLASSPATH");
    let bytes = rivo_process::run(cmd, budget, MAX_FILE_BYTES as usize)
        .await?
        .checked()?;
    let text = String::from_utf8(bytes)?;
    if !source {
        return Ok(format!(
            "// JVM bytecode (javap). Install Vineflower for decompiled Java.\n{text}"
        ));
    }
    let body = text
        .split_once('\n')
        .filter(|(header, _)| header.starts_with("==== "))
        .map_or(text.as_str(), |(_, body)| body);
    ensure!(
        !body.trim().is_empty() && !body.contains("Couldn't be decompiled"),
        "Vineflower could not decompile this class"
    );
    Ok(body.to_owned())
}
