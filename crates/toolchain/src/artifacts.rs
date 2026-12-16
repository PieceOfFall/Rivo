//! Pinned standalone tools. The service never downloads a JAR on its own.
use anyhow::{Context, Result, ensure};
use directories::BaseDirs;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

#[derive(Deserialize)]
struct Jar {
    variable: String,
    artifact: String,
    sha256: String,
}
static TOOLS: LazyLock<BTreeMap<String, Jar>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../artifacts.json")).expect("embedded toolchain manifest")
});

pub fn optional(name: &str) -> Result<Option<PathBuf>> {
    let jar = TOOLS.get(name).context("Unknown toolchain artifact")?;
    if let Some(path) = env::var_os(&jar.variable).map(PathBuf::from) {
        ensure!(
            path.is_absolute() && path.is_file(),
            "Set {} to a trusted absolute JAR path",
            jar.variable
        );
        return Ok(Some(path));
    }
    let Some(base) = BaseDirs::new() else {
        return Ok(None);
    };
    let file = Path::new(&jar.artifact)
        .file_name()
        .context("Invalid artifact path")?;
    let path = base.data_local_dir().join("rivo/toolchains").join(file);
    if !path.is_file() {
        return Ok(None);
    }
    ensure!(
        path.metadata()?.len() <= 128 * 1024 * 1024,
        "Invalid {name} tool size"
    );
    let digest = Sha256::digest(fs::read(&path)?);
    let actual = digest
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    ensure!(actual == jar.sha256, "Unexpected {name} checksum");
    Ok(Some(path))
}
pub fn required(name: &str) -> Result<PathBuf> {
    optional(name)?.with_context(|| {
        format!(
            "Install {name} with tools/setup/artifacts.py or set {}",
            TOOLS[name].variable
        )
    })
}
