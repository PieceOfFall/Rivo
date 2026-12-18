//! Resolve the SDK that supplies the project's APIs separately from the
//! host that starts standalone tooling. Only trusted process settings and
//! absolute PATH entries may supply a JDK, never a path in a project file.
use crate::commands::executable;
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use tokio::process::Command;

pub use rivo_project::java_major as version;

pub fn major(home: &Path) -> Option<u16> {
    let release = home.join("release");
    if release
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() < 128 * 1024)
        && let Ok(data) = fs::read_to_string(release)
        && let Some(major) = data
            .lines()
            .find_map(|l| l.strip_prefix("JAVA_VERSION="))
            .and_then(|v| version(v.trim_matches('"')))
    {
        return Some(major);
    }
    home.join("jre/lib/rt.jar").is_file().then_some(8)
}

fn has_jdk_layout(home: &Path) -> bool {
    home.join("release").is_file()
        || home.join("jre/lib/rt.jar").is_file()
        || home.join("lib/modules").is_file()
        || home.join("jmods").is_dir()
        || home.join("lib/tools.jar").is_file()
}

fn valid(home: &Path) -> bool {
    home.is_absolute()
        && ["java", "javac"]
            .iter()
            .all(|name| home.join("bin").join(executable(name)).is_file())
        && has_jdk_layout(home)
}

fn canonical_valid(home: PathBuf) -> Option<PathBuf> {
    if !valid(&home) {
        return None;
    }
    Some(rivo_core::canonical_path(&home).unwrap_or(home))
}

fn on_path() -> impl Iterator<Item = PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let candidates = env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .collect::<Vec<_>>();
    candidates.into_iter().filter_map(|d| {
        let javac = rivo_core::canonical_path(&d.join(executable("javac"))).ok()?;
        canonical_valid(javac.parent()?.parent()?.to_owned())
    })
}

pub fn java_home() -> Option<PathBuf> {
    if let Some(requested) = env::var_os("RIVO_JAVA_HOME").map(PathBuf::from) {
        return canonical_valid(requested);
    }
    env::var_os("JAVA_HOME")
        .map(PathBuf::from)
        .and_then(canonical_valid)
        .or_else(|| on_path().next())
}
pub fn project_home() -> Result<PathBuf> {
    java_home().context("Set RIVO_JAVA_HOME or JAVA_HOME to a JDK containing java and javac")
}

pub fn tools_home() -> Result<PathBuf> {
    let modern = |home: &PathBuf| valid(home) && major(home).is_some_and(|v| v >= 17);
    if let Some(dir) = env::var_os("RIVO_TOOLS_JAVA_HOME").map(PathBuf::from) {
        let dir = canonical_valid(dir)
            .filter(modern)
            .context("RIVO_TOOLS_JAVA_HOME must point to a JDK 17 or later")?;
        return Ok(dir);
    }
    java_home()
        .into_iter()
        .chain(
            ["JAVA_HOME", "JAVA21_HOME", "JAVA17_HOME"]
                .into_iter()
                .filter_map(env::var_os)
                .map(PathBuf::from)
                .filter_map(canonical_valid),
        )
        .chain(on_path())
        .find(modern)
        .context("This tool needs JDK 17 or later. Set RIVO_TOOLS_JAVA_HOME separately from the project's JDK")
}
pub fn tool(home: &Path, name: &str) -> PathBuf {
    home.join("bin").join(executable(name))
}

pub fn project_environment(cmd: &mut Command, home: &Path) -> Result<()> {
    let path = env::var_os("PATH").unwrap_or_default();
    let dirs = std::iter::once(home.join("bin")).chain(env::split_paths(&path));
    cmd.env("JAVA_HOME", home)
        .env("PATH", env::join_paths(dirs)?);
    Ok(())
}

pub fn host_command(name: &str) -> Result<Command> {
    let home = tools_home()?;
    let mut cmd = Command::new(tool(&home, name));
    cmd.env("JAVA_HOME", home);
    Ok(cmd)
}

pub fn compiler(home: &Path, target: Option<u16>) -> Result<Command> {
    let mut cmd = Command::new(tool(home, "javac"));
    cmd.env("JAVA_HOME", home);
    if let Some(target) = target {
        if let Some(v) = major(home) {
            ensure!(
                v >= target,
                "JDK {v} cannot compile Java {target}. Set RIVO_JAVA_HOME to the project JDK"
            );
            if v == 8 {
                ensure!(target == 8, "Expected a Java 8 source level with JDK 8");
                cmd.args(["-source", "1.8", "-target", "1.8"]);
                return Ok(cmd);
            }
        }
        cmd.arg("--release").arg(target.to_string());
    }
    Ok(cmd)
}

pub fn kotlin_compiler(home: &Path, target: Option<u16>) -> Result<Command> {
    let host = tools_home()?;
    let mut cmd = if let Some(kotlin) = crate::commands::kotlin_home()? {
        // Loading the classes straight from the distribution avoids eagerly
        // reading the entire compiler into the launcher preloader's heap.
        let mut cmd = Command::new(tool(&host, "java"));
        cmd.args([
            "-Xmx384m",
            "-XX:ActiveProcessorCount=2",
            "-XX:TieredStopAtLevel=1",
            "-Djava.awt.headless=true",
            "-Dfile.encoding=UTF-8",
        ]);
        if major(&host).is_some_and(|v| v >= 24) {
            cmd.args([
                "--enable-native-access=ALL-UNNAMED",
                "--sun-misc-unsafe-memory-access=allow",
            ]);
        }
        cmd.arg(format!("-Djava.io.tmpdir={}", env::temp_dir().display()))
            .arg(format!("-Dkotlin.home={}", kotlin.display()))
            .arg("-cp")
            .arg(kotlin.join("lib/*"))
            .arg("org.jetbrains.kotlin.cli.jvm.K2JVMCompiler");
        cmd
    } else {
        let launcher = crate::commands::locate("kotlinc")
            .context("Install kotlinc on PATH or set RIVO_KOTLIN_HOME")?;
        let mut cmd = Command::new(launcher);
        cmd.env("JAVACMD", tool(&host, "java"));
        cmd
    };
    cmd.env("JAVA_HOME", &host);
    let sdk = major(home);
    let level = target.or(sdk);
    if let Some(v) = level {
        ensure!(
            sdk.is_none_or(|sdk| v <= sdk),
            "Kotlin target {v} exceeds project SDK"
        );
        cmd.arg("-jvm-target").arg(if v == 8 {
            "1.8".to_owned()
        } else {
            v.to_string()
        });
        if Some(v) != sdk {
            cmd.arg(format!("-Xjdk-release={v}"));
            return Ok(cmd);
        }
    }
    cmd.arg("-jdk-home").arg(home);
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_stub_bin_directories_without_jdk_markers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let stub = dir.path().join("usr");
        fs::create_dir_all(stub.join("bin"))?;
        for name in ["java", "javac"] {
            fs::write(stub.join("bin").join(executable(name)), b"")?;
        }
        assert!(!valid(&stub));
        assert!(canonical_valid(stub.clone()).is_none());

        fs::write(stub.join("release"), "JAVA_VERSION=\"21.0.2\"\n")?;
        assert!(valid(&stub));
        assert_eq!(
            canonical_valid(stub.clone()),
            Some(rivo_core::canonical_path(&stub)?)
        );
        Ok(())
    }
}
