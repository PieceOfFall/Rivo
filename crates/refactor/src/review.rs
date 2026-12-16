//! A preview is valid for one project, request, source snapshot, set of
//! module Java releases and resulting edits. Keep the hash order deterministic.
use crate::{Plan, Stop};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use std::collections::BTreeMap;

pub(super) fn reviewed(result: Result<Plan>) -> Result<Plan> {
    match result {
        Ok(plan) => Ok(plan),
        Err(e) => Ok(Plan {
            result: e.downcast::<Stop>()?.0,
            changes: vec![],
            moved: BTreeMap::new(),
        }),
    }
}

pub(super) fn fingerprint(
    domain: &'static str,
    project: &Project,
    request: &impl serde::Serialize,
    db: &Snapshot,
    budget: &Budget,
) -> Result<blake3::Hasher> {
    let mut hash = blake3::Hasher::new_derive_key(domain);
    let mut part = |data: &[u8]| {
        hash.update(&(data.len() as u64).to_le_bytes());
        hash.update(data);
    };
    part(project.root().as_os_str().as_encoded_bytes());
    part(&serde_json::to_vec(request)?);
    for (id, file) in db.files.iter().enumerate() {
        budget.check()?;
        part(file.path.as_bytes());
        part(&file.unit.hash);
        part(&db.release(id as u32).unwrap_or_default().to_le_bytes());
    }
    Ok(hash)
}
