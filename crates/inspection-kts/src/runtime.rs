//! Build the compiler ABI adapter in the user cache only when first requested.
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_toolchain::jdk;
use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};
use tokio::process::Command;

const BRIDGE: &str = include_str!("../bridge/PsiBridge.java");
static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

pub(crate) struct Runtime {
    _slot: tokio::sync::SemaphorePermit<'static>,
    pub lib: PathBuf,
    pub bridge: PathBuf,
    pub cache: PathBuf,
}

fn compiler() -> Result<PathBuf> {
    let home = rivo_toolchain::commands::kotlin_home()?
        .context("Set RIVO_KOTLIN_HOME to a standalone Kotlin 2.5 compiler distribution")?;
    Ok(home.join("lib"))
}

impl Runtime {
    pub async fn prepare(budget: &Budget) -> Result<Self> {
        let slot = tokio::select! {
            permit=WORKERS.acquire()=>permit?,
            _=budget.cancel.cancelled()=>anyhow::bail!("Request cancelled"),
            _=tokio::time::sleep(budget.remaining())=>anyhow::bail!("Timed out waiting for Kotlin toolchain"),
        };
        let home = jdk::tools_home()?;
        let lib = compiler()?;
        let compiler = lib.join("kotlin-compiler.jar");
        let metadata = fs::metadata(&compiler)?;
        let mut id = blake3::Hasher::new();
        id.update(BRIDGE.as_bytes());
        id.update(home.as_os_str().as_encoded_bytes());
        id.update(lib.as_os_str().as_encoded_bytes());
        id.update(format!("{}:{:?}", metadata.len(), metadata.modified()?).as_bytes());
        let cache = Project::cache_base()?
            .join("inspection-kts")
            .join(id.finalize().to_hex().as_str());
        fs::create_dir_all(&cache)?;
        let bridge = cache.join("psi");
        let compiled = bridge.join("rivo/bridge/PsiBridge.class");
        if !compiled.is_file() {
            let temp = tempfile::tempdir_in(&cache)?;
            fs::write(temp.path().join("PsiBridge.java"), BRIDGE)?;
            let mut cmd = jdk::host_command("javac")?;
            cmd.current_dir(temp.path())
                .args(["-J-Xmx256m", "-proc:none", "-encoding", "UTF-8", "-cp"])
                .arg(lib.join("*"))
                .args(["-d", ".", "PsiBridge.java"]);
            let out = rivo_process::run(cmd, budget, 128 * 1024).await?;
            ensure!(
                out.success(),
                "Cannot build Kotlin 2.5 PSI adapter. {}",
                out.text()
            );
            if let Err(e) = fs::rename(temp.path(), &bridge)
                && !compiled.is_file()
            {
                return Err(e.into());
            }
        }
        Ok(Self {
            _slot: slot,
            lib,
            bridge,
            cache,
        })
    }

    pub fn command(&self, dir: &Path, extra: &[PathBuf], main: &str) -> Result<Command> {
        let mut path = vec![self.bridge.clone(), self.lib.join("*")];
        path.extend_from_slice(extra);
        let cp: OsString = env::join_paths(path)?;
        let mut cmd = jdk::host_command("java")?;
        cmd.current_dir(dir)
            .args([
                "-Xmx384m",
                "-Djava.awt.headless=true",
                "-Dfile.encoding=UTF-8",
                "-XX:ActiveProcessorCount=2",
                "-cp",
            ])
            .arg(cp)
            .arg(main);
        Ok(cmd)
    }
}
