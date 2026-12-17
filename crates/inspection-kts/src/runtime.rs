//! Reserve a worker before starting a compiler or parser. Only compiled user
//! scripts use the disk cache. PSI requests never create an adapter or class.
use anyhow::{Context, Result};
use rivo_core::{Budget, Project};
use rivo_toolchain::jdk;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tokio::process::Command;

static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

pub(crate) struct Runtime {
    _slot: tokio::sync::SemaphorePermit<'static>,
    pub lib: PathBuf,
    home: PathBuf,
}

pub(super) fn compiler() -> Result<PathBuf> {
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
        budget.check()?;
        Ok(Self {
            _slot: slot,
            lib: compiler()?,
            home: jdk::tools_home()?,
        })
    }

    pub fn script_cache(&self) -> Result<PathBuf> {
        let metadata = fs::metadata(self.lib.join("kotlin-compiler.jar"))?;
        let mut id = blake3::Hasher::new();
        id.update(self.home.as_os_str().as_encoded_bytes());
        id.update(self.lib.as_os_str().as_encoded_bytes());
        id.update(format!("{}:{:?}", metadata.len(), metadata.modified()?).as_bytes());
        let cache = Project::cache_base()?
            .join("inspection-kts")
            .join(id.finalize().to_hex().as_str())
            .join("scripts");
        fs::create_dir_all(&cache)?;
        Ok(cache.canonicalize()?)
    }

    pub fn worker(&self, dir: &Path) -> Result<Command> {
        let mut cmd = crate::worker::command()?;
        cmd.current_dir(dir).env("JAVA_HOME", &self.home).env(
            "KOTLIN_HOME",
            self.lib.parent().context("Missing Kotlin directory")?,
        );
        Ok(cmd)
    }
}
