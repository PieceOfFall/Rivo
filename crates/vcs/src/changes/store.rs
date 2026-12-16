use super::{List, State};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project, slash};
use roxmltree::{Document, ParsingOptions};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::PathBuf,
};

pub(super) struct Store {
    path: PathBuf,
    _lock: rivo_core::ExclusiveLock,
}
const LIMIT: u64 = 32 * 1024 * 1024;

impl Store {
    pub async fn open(project: &Project, budget: &Budget) -> Result<Self> {
        let dir = project.cache_dir()?;
        let path = dir.join("changelists.lock");
        loop {
            budget.check()?;
            match rivo_core::ExclusiveLock::try_open(&path) {
                Ok(lock) => {
                    return Ok(Self {
                        path: dir.join("changelists.json"),
                        _lock: lock,
                    });
                }
                Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
                Err(std::fs::TryLockError::WouldBlock) => {
                    tokio::select! {
                        _=budget.cancel.cancelled()=>anyhow::bail!("Request cancelled"),
                        _=tokio::time::sleep(std::time::Duration::from_millis(8).min(budget.remaining()))=>{}
                    }
                }
            }
        }
    }
    pub fn read(&self, project: &Project) -> Result<State> {
        if !self.path.try_exists()? {
            return initial(project);
        }
        let metadata = self.path.symlink_metadata()?;
        ensure!(
            metadata.is_file() && metadata.len() <= LIMIT,
            "Invalid changelist store"
        );
        let data: State = serde_json::from_reader(File::open(&self.path)?)?;
        ensure!(
            data.index(&data.active).is_some(),
            "Missing active changelist"
        );
        Ok(data)
    }
    pub fn write(&self, state: &State) -> Result<()> {
        let data = serde_json::to_vec(state)?;
        ensure!(
            data.len() as u64 <= LIMIT,
            "Changelist cache exceeds size limit"
        );
        if fs::read(&self.path).is_ok_and(|old| old == data) {
            return Ok(());
        }
        let mut stage = tempfile::NamedTempFile::new_in(
            self.path.parent().context("Missing cache directory")?,
        )?;
        stage.write_all(&data)?;
        stage.as_file().sync_all()?;
        stage.persist(&self.path)?;
        Ok(())
    }
}

/// Seed from the IDEA workspace once. Thereafter our user-local cache owns
/// grouping and never overwrites workspace.xml or any Git metadata.
fn initial(p: &Project) -> Result<State> {
    let mut active = String::new();
    let mut lists = Vec::new();
    let mut membership = BTreeMap::new();
    if let Some(xml) = p.snapshot(".idea/workspace.xml")? {
        let doc = Document::parse_with_options(
            &xml,
            ParsingOptions {
                nodes_limit: 150_000,
                ..Default::default()
            },
        )?;
        for node in doc.descendants().filter(|n| {
            n.has_tag_name("list")
                && n.parent().and_then(|p| p.attribute("name")) == Some("ChangeListManager")
        }) {
            let Some(name) = node.attribute("name").filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            let mut list = List::new(
                name.to_owned(),
                node.attribute("comment").map(str::to_string),
            );
            if let Some(id) = node.attribute("id") {
                list.id = id.to_owned();
            }
            if node.attribute("default") == Some("true") {
                active = name.to_owned();
            }
            list.read_only = node.attribute("readOnly") == Some("true");
            for change in node.children().filter(|n| n.has_tag_name("change")) {
                if let Some(path) = change
                    .attribute("afterPath")
                    .or_else(|| change.attribute("beforePath"))
                    && let Ok(path) =
                        p.relative(path.strip_prefix("$PROJECT_DIR$/").unwrap_or(path))
                {
                    membership.insert(slash(&path), name.to_owned());
                }
            }
            lists.push(list);
            ensure!(lists.len() <= 1024, "Too many changelists");
        }
    }
    if lists.is_empty() {
        lists.push(List::new("Changes".into(), None));
    }
    if active.is_empty() {
        active = lists[0].name.clone();
    }
    Ok(State {
        lists,
        active,
        membership,
    })
}
