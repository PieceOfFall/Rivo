//! Each project has an independent, size-limited report store. A writer
//! holds the run lock from process launch until report publication. A crash
//! during conversion leaves the raw data available for a later request.
use crate::model::Report;
use anyhow::{Context, Result, ensure};
use rivo_core::Project;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

pub(super) const LIMIT: u64 = 128 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(super) struct Metadata {
    pub paths: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub excluded: BTreeMap<String, String>,
    pub exact: bool,
    pub tests: bool,
}

#[derive(Clone)]
pub(super) struct Store {
    pub id: String,
    pub dir: PathBuf,
}

pub(super) fn bytes(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    let file = fs::File::open(path)?;
    ensure!(
        file.metadata()?.len() <= LIMIT,
        "Coverage data exceeds 128 MiB"
    );
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= LIMIT, "Coverage data exceeds 128 MiB");
    Ok(data)
}

fn atomic(path: &Path, data: &impl Serialize) -> Result<()> {
    let mut tmp = NamedTempFile::new_in(path.parent().context("Missing cache directory")?)?;
    serde_json::to_writer(tmp.as_file_mut(), data)?;
    ensure!(
        tmp.as_file().metadata()?.len() <= LIMIT,
        "Coverage report exceeds 128 MiB"
    );
    tmp.persist(path)?;
    Ok(())
}

impl Store {
    pub fn create(project: &Project, meta: &Metadata) -> Result<(Self, rivo_core::ExclusiveLock)> {
        let base = project.cache_dir()?.join("coverage");
        fs::create_dir_all(&base)?;
        let id = Uuid::new_v4().to_string();
        let dir = base.join(&id);
        fs::create_dir(&dir)?;
        let lock = rivo_core::ExclusiveLock::try_open(dir.join(".lock"))?;
        atomic(&dir.join("input.json"), meta)?;
        let store = Store { id, dir };
        store.prune()?;
        Ok((store, lock))
    }

    pub fn lookup(project: &Project, id: &str) -> Result<Self> {
        let dir = project.cache_dir()?.join("coverage");
        ensure!(
            Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id) && dir.join(id).is_dir(),
            "Coverage run '{id}' was not found or has been evicted."
        );
        Ok(Self {
            id: id.into(),
            dir: dir.join(id),
        })
    }

    pub fn metadata(&self) -> Result<Metadata> {
        Ok(serde_json::from_slice(&bytes(
            &self.dir.join("input.json"),
        )?)?)
    }
    pub fn loaded(&self) -> bool {
        self.dir.join("report.json").is_file()
    }
    pub fn read(&self) -> Result<Report> {
        Ok(serde_json::from_slice(&bytes(
            &self.dir.join("report.json"),
        )?)?)
    }
    pub fn save(&self, report: &Report) -> Result<()> {
        atomic(&self.dir.join("report.json"), report)?;
        // No execution output or program arguments are retained.
        for name in [
            "input.json",
            "session.ic",
            "session.exec",
            "report.xml",
            "agent.args",
        ] {
            let file = self.dir.join(name);
            if file.is_file() {
                fs::remove_file(file)?;
            }
        }
        self.prune()
    }

    fn prune(&self) -> Result<()> {
        let mut runs = Vec::new();
        for entry in fs::read_dir(self.dir.parent().context("Missing parent")?)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir()
                || Uuid::parse_str(&entry.file_name().to_string_lossy()).is_err()
            {
                continue;
            }
            let dir = entry.path();
            if dir == self.dir {
                continue;
            }
            if let Ok(meta) = dir.metadata() {
                runs.push((meta.modified()?, dir));
            }
        }
        runs.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
        let mut size = dir_size(&self.dir);
        for (i, (_, dir)) in runs.into_iter().enumerate() {
            let bytes = dir_size(&dir);
            if i >= 15 || size.saturating_add(bytes) > 512 * 1024 * 1024 {
                if let Ok(_lock) = rivo_core::ExclusiveLock::try_open(dir.join(".lock")) {
                    fs::remove_dir_all(dir)?;
                }
            } else {
                size += bytes;
            }
        }
        Ok(())
    }
}

fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.metadata().ok())
        .map(|meta| meta.len())
        .sum()
}
