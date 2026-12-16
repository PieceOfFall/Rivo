//! Select a Gradle host independently of the project SDK.
mod bridge;
mod cache;
mod inputs;
mod model;
mod paths;
mod workspace;
use crate::{commands, jdk};
use anyhow::{Context, Result, ensure};
pub(crate) use bridge::for_compile;
pub use bridge::{launch, sync};
pub use cache::load;
pub use model::{Entry, Model, Module, Roots, Scope};
use rivo_core::Project;
use std::{fs, io::Write, path::PathBuf};
use tokio::process::Command;
pub use workspace::workspace;

pub(crate) fn distribution_major(p: &Project) -> Result<Option<u16>> {
    let distribution = p
        .snapshot("gradle/wrapper/gradle-wrapper.properties")?
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.trim().strip_prefix("distributionUrl=").map(str::to_owned))
        })
        .or_else(|| {
            let path = commands::locate("gradle")?.canonicalize().ok()?;
            Some(path.parent()?.parent()?.file_name()?.to_str()?.to_owned())
        });
    Ok(distribution
        .as_deref()
        .and_then(|s| s.rsplit_once("gradle-"))
        .and_then(|(_, v)| v.split('.').next()?.parse().ok()))
}

pub fn script(content: &str) -> Result<PathBuf> {
    let dir = Project::cache_base()?.join("gradle");
    fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    let path = dir.join(format!(
        "{}.gradle",
        blake3::hash(content.as_bytes()).to_hex()
    ));
    if !path.is_file() {
        let mut stage = tempfile::NamedTempFile::new_in(dir)?;
        stage.write_all(content.as_bytes())?;
        if let Err(e) = stage.persist_noclobber(&path)
            && !path.is_file()
        {
            return Err(e.into());
        }
    }
    let m = path.symlink_metadata()?;
    ensure!(
        m.is_file() && m.len() == content.len() as u64 && fs::read_to_string(&path)? == content,
        "Unexpected Gradle init file in cache"
    );
    Ok(path)
}

pub(crate) fn configure(cmd: &mut Command, p: &Project) -> Result<()> {
    let Some(sdk) = jdk::java_home() else {
        ensure!(
            std::env::var_os("RIVO_JAVA_HOME").is_none(),
            "Invalid RIVO_JAVA_HOME"
        );
        return Ok(());
    };
    jdk::project_environment(cmd, &sdk)?;
    let Some(version) = jdk::major(&sdk) else {
        return Ok(());
    };
    if version >= 17 || distribution_major(p)?.is_some_and(|v| v < 9) {
        return Ok(());
    }
    let host = jdk::tools_home().context("Gradle 9+ requires JDK 17+ as its host")?;
    cmd.env("JAVA_HOME", &host)
        .arg(format!("-Dorg.gradle.java.home={}", host.display()))
        .arg(format!("-Drivo.project.java={version}"))
        .arg(format!("-Drivo.project.java.home={}", sdk.display()))
        .arg(format!(
            "-Porg.gradle.java.installations.paths={}",
            sdk.display()
        ))
        .arg("-Porg.gradle.java.installations.auto-detect=false")
        .arg("-Porg.gradle.java.installations.auto-download=false")
        .arg("--init-script")
        .arg(script(include_str!("../gradle/project-sdk.gradle"))?);
    Ok(())
}
