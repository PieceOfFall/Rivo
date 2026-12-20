//! Atomic SDK caches. Keep the runtime graph independent of source changes.
//! Failed writes leave the in-memory query usable. No method key is used
//! before checking both the digest and ID bounds.
use super::{build, graph::Graph};
use crate::roots::Root;
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
};

const MAX_SIZE: u64 = 64 << 20;

pub(super) struct File {
    limit: u64,
    path: PathBuf,
    revision: blake3::Hash,
}

impl File {
    pub(super) fn sources(roots: &[Root], archives: &[Root]) -> Option<Self> {
        let mut file = Self::for_roots(roots)?;
        file.path = Project::cache_base()
            .ok()?
            .join("sdk-source-calls-v1")
            .join(file.path.file_name()?);
        file.limit = 8 << 20;
        let mut hasher = blake3::Hasher::new();
        hasher.update(file.revision.as_bytes());
        hasher.update(b"source-bindings-v17");
        // Library order can affect name visibility, even when all
        // navigable origins are in the SDK sources.
        for root in archives {
            hasher.update(root.path.as_os_str().as_encoded_bytes());
            hasher.update(&[0]);
            hasher.update(root.stamp.cache_key()?.as_bytes());
        }
        file.revision = hasher.finalize();
        Some(file)
    }

    fn for_roots(roots: &[Root]) -> Option<Self> {
        let home = roots.first()?.owner.root();
        let id = blake3::hash(home.as_os_str().as_encoded_bytes()).to_hex();
        let path = Project::cache_base()
            .ok()?
            .join("sdk-calls-v1")
            .join(id.as_str());
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"class-attributes-v15");
        for root in roots {
            hasher.update(root.path.as_os_str().as_encoded_bytes());
            hasher.update(&[0]);
            hasher.update(root.stamp.cache_key()?.as_bytes());
            hasher.update(&[0]);
        }
        Some(Self {
            path,
            limit: MAX_SIZE,
            revision: hasher.finalize(),
        })
    }

    pub(super) fn read<T: serde::de::DeserializeOwned>(&self) -> Option<T> {
        let meta = self.path.symlink_metadata().ok()?;
        if !meta.is_file() || !(65..=self.limit).contains(&meta.len()) {
            return None;
        }
        let mut input = fs::File::open(&self.path).ok()?;
        let mut header = [0; 64];
        input.read_exact(&mut header).ok()?;
        if header[..32] != self.revision.as_bytes()[..] {
            return None;
        }
        let mut bytes = vec![0; meta.len() as usize - 64];
        input.read_exact(&mut bytes).ok()?;
        if header[32..] != blake3::hash(&bytes).as_bytes()[..] {
            return None;
        }
        postcard::from_bytes(&bytes).ok()
    }

    pub(super) fn write(&self, data: &impl serde::Serialize, budget: &Budget) -> Result<()> {
        let base = self.path.parent().expect("cache path has a parent");
        fs::create_dir_all(base)?;
        let mut stage = tempfile::NamedTempFile::new_in(base)?;
        let bytes = postcard::to_allocvec(data)?;
        ensure!(
            bytes.len() as u64 + 64 <= self.limit,
            "SDK index exceeds disk limit"
        );
        budget.check()?;
        stage.write_all(self.revision.as_bytes())?;
        stage.write_all(blake3::hash(&bytes).as_bytes())?;
        stage.write_all(&bytes)?;
        stage.persist(&self.path)?;
        Ok(())
    }
}

pub(super) fn load(
    roots: &[Root],
    sources: Option<&super::Catalog>,
    budget: &Budget,
) -> Result<(Graph, Option<super::attached::Scan>)> {
    let file = File::for_roots(roots);
    if let Some(graph) = file.as_ref().and_then(File::read::<Graph>)
        && graph.valid(roots.len())
    {
        budget.check()?;
        return Ok((graph, None));
    }
    budget.check()?;
    let (graph, guards) =
        super::attached::build_with_guards(sources, budget, || build::build(roots, budget))?;
    if let Some(file) = file {
        let _ = file.write(&graph, budget);
    }
    budget.check()?;
    Ok((graph, guards))
}
