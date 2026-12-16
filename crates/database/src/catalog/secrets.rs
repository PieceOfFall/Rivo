use super::{Entry, Login, Project};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{env, fs, path::PathBuf};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Credential {
    project_path: PathBuf,
    connection_id: String,
    jdbc_url: String,
    #[serde(default)]
    user: String,
    #[serde(default)]
    password: String,
}

pub(super) fn read(project: &Project, row: &Entry) -> Result<Login> {
    let Some(path) = env::var_os("RIVO_DATABASE_CREDENTIALS").map(PathBuf::from) else {
        return Ok(Login::default());
    };
    ensure!(
        path.is_absolute() && !path.canonicalize()?.starts_with(project.root()),
        "Use an absolute credentials file outside the project"
    );
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= 262_144,
        "Expected a small regular database credentials file"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            meta.permissions().mode() & 0o077 == 0,
            "Restrict database credentials file permissions to 0600"
        );
    }
    let records: Vec<Credential> = serde_json::from_slice(&fs::read(path)?)
        .ok()
        .context("Invalid database credentials file")?;
    Ok(records
        .into_iter()
        .find(|r| {
            r.project_path == project.root() && r.connection_id == row.id && r.jdbc_url == row.url
        })
        .map(|r| Login::new(r.user, r.password))
        .unwrap_or_default())
}
