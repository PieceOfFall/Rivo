//! One atomic cache file per SDK installation, independent of workspaces.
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

struct File {
    path: PathBuf,
    revision: blake3::Hash,
}

impl File {
    fn for_roots(roots: &[Root]) -> Option<Self> {
        let home = roots.first()?.owner.root();
        let id = blake3::hash(home.as_os_str().as_encoded_bytes()).to_hex();
        let path = Project::cache_base()
            .ok()?
            .join("sdk-calls-v1")
            .join(id.as_str());
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"class-attributes-v7");
        for root in roots {
            hasher.update(root.path.as_os_str().as_encoded_bytes());
            hasher.update(&[0]);
            hasher.update(root.stamp.cache_key()?.as_bytes());
            hasher.update(&[0]);
        }
        Some(Self {
            path,
            revision: hasher.finalize(),
        })
    }

    fn read(&self, roots: usize) -> Option<Graph> {
        let meta = self.path.symlink_metadata().ok()?;
        if !meta.is_file() || !(65..=MAX_SIZE).contains(&meta.len()) {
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
        let graph: Graph = postcard::from_bytes(&bytes).ok()?;
        graph.valid(roots).then_some(graph)
    }

    fn write(&self, graph: &Graph, budget: &Budget) -> Result<()> {
        let base = self.path.parent().expect("cache path has a parent");
        fs::create_dir_all(base)?;
        let mut stage = tempfile::NamedTempFile::new_in(base)?;
        let bytes = postcard::to_allocvec(graph)?;
        ensure!(
            bytes.len() as u64 + 64 <= MAX_SIZE,
            "SDK graph exceeds disk limit"
        );
        budget.check()?;
        stage.write_all(self.revision.as_bytes())?;
        stage.write_all(blake3::hash(&bytes).as_bytes())?;
        stage.write_all(&bytes)?;
        stage.persist(&self.path)?;
        Ok(())
    }
}

pub(super) fn load(roots: &[Root], budget: &Budget) -> Result<Graph> {
    let Some(file) = File::for_roots(roots) else {
        return build::build(roots, budget);
    };
    if let Some(graph) = file.read(roots.len()) {
        budget.check()?;
        return Ok(graph);
    }
    budget.check()?;
    let graph = build::build(roots, budget)?;
    let _ = file.write(&graph, budget);
    budget.check()?;
    Ok(graph)
}
