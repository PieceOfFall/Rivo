//! Build commands never pass through a command shell. A project wrapper is
//! executable project code and follows the same trust boundary as compilation.
use anyhow::{Context, Result, ensure};
use rivo_core::Project;
use std::{
    env,
    path::{Path, PathBuf},
};
use tokio::process::Command;

pub use crate::jdk::java_home;
pub(crate) fn executable(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

fn command_candidates(name: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        if Path::new(name).extension().is_some() {
            vec![name.to_owned()]
        } else {
            vec![
                format!("{name}.exe"),
                format!("{name}.cmd"),
                format!("{name}.bat"),
            ]
        }
    }
    #[cfg(not(windows))]
    {
        vec![name.to_owned()]
    }
}

pub fn locate(name: &str) -> Option<PathBuf> {
    let candidates = command_candidates(name);
    env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .find_map(|dir| {
            candidates
                .iter()
                .map(|candidate| dir.join(candidate))
                .find(|p| p.is_file())
        })
}
pub fn java_tool(name: &str) -> PathBuf {
    java_home()
        .map(|home| home.join("bin").join(executable(name)))
        .unwrap_or_else(|| name.into())
}

fn command(p: &Project, exe: impl AsRef<Path>) -> Command {
    let mut cmd = Command::new(exe.as_ref());
    cmd.current_dir(p.root());
    if let Some(home) = java_home() {
        cmd.env("JAVA_HOME", home);
    }
    cmd
}
fn wrapped(p: &Project, wrapper: &str, global: &str) -> Result<Command> {
    let path = p.root().join(wrapper);
    if path.symlink_metadata().is_ok() {
        let canonical = rivo_core::canonical_path(&path).context("Invalid wrapper")?;
        ensure!(
            canonical.starts_with(p.root()) && canonical.is_file(),
            "Wrapper must be a project file"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if canonical.metadata()?.permissions().mode() & 0o111 == 0 {
                let mut sh = command(p, "/bin/sh");
                sh.arg(canonical);
                return Ok(sh);
            }
        }
        Ok(command(p, canonical))
    } else {
        Ok(command(p, global))
    }
}

pub fn maven(p: &Project) -> Result<Command> {
    let mut cmd = wrapped(p, if cfg!(windows) { "mvnw.cmd" } else { "mvnw" }, "mvn")?;
    if java_home().is_some() || env::var_os("RIVO_JAVA_HOME").is_some() {
        crate::jdk::project_environment(&mut cmd, &crate::jdk::project_home()?)?;
    }
    cmd.args([
        "--batch-mode",
        "--no-transfer-progress",
        "-Dstyle.color=never",
    ]);
    if let Some(settings) = env::var_os("RIVO_MAVEN_SETTINGS") {
        cmd.arg("--settings").arg(settings);
    }
    if let Some(repository) = env::var_os("RIVO_MAVEN_REPO") {
        cmd.arg(format!(
            "-Dmaven.repo.local={}",
            Path::new(&repository).display()
        ));
    }
    Ok(cmd)
}

pub fn gradle(p: &Project) -> Result<Command> {
    let mut cmd = wrapped(
        p,
        if cfg!(windows) {
            "gradlew.bat"
        } else {
            "gradlew"
        },
        "gradle",
    )?;
    cmd.args(["--no-daemon", "--console=plain", "--max-workers=4"]);
    crate::gradle::configure(&mut cmd, p)?;
    Ok(cmd)
}

/// Resolve an explicitly selected SDK first. Reject a broken override instead
/// of silently compiling or running against a different Kotlin installation.
pub fn kotlin_home() -> Result<Option<PathBuf>> {
    if let Some(dir) = env::var_os("RIVO_KOTLIN_HOME")
        .or_else(|| env::var_os("KOTLIN_HOME"))
        .map(PathBuf::from)
    {
        ensure!(
            dir.is_absolute() && dir.join("lib/kotlin-compiler.jar").is_file(),
            "Kotlin SDK must be an absolute directory containing lib/kotlin-compiler.jar"
        );
        return Ok(Some(rivo_core::canonical_path(&dir)?));
    }
    Ok(locate("kotlinc")
        .and_then(|p| rivo_core::canonical_path(&p).ok())
        .and_then(|p| Some(p.parent()?.parent()?.to_owned()))
        .filter(|p| p.join("lib/kotlin-compiler.jar").is_file()))
}

pub fn kotlin_libs() -> Vec<PathBuf> {
    let Ok(Some(home)) = kotlin_home() else {
        return vec![];
    };
    [
        "kotlin-stdlib.jar",
        "kotlin-stdlib-jdk8.jar",
        "annotations-13.0.jar",
    ]
    .iter()
    .map(|file| home.join("lib").join(file))
    .filter(|p| p.is_file())
    .collect()
}
