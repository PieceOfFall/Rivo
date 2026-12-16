//! Recompute each generated method for the proposed field name. A change
//! that would suppress a method (including a collision) is not a safe edit.
use crate::Stop;
use anyhow::Result;
use rivo_java::{Snapshot, SymbolId};
use std::collections::BTreeMap;

pub(crate) fn rename_methods(
    db: &Snapshot,
    id: SymbolId,
    new: &str,
) -> Result<BTreeMap<String, String>> {
    let existing = db.lombok_members(id);
    let mut mappings = BTreeMap::new();
    if existing.is_empty() {
        return Ok(mappings);
    }
    let projected = db.lombok_members_named(id, new);
    for old in existing {
        let Some(target) = projected.iter().find(|m| m.role == old.role) else {
            return Err(Stop::conflict(
                db.path(id.file),
                format!(
                    "Renaming this field would remove or shadow the generated method '{}'.",
                    old.name
                ),
            )
            .into());
        };
        if let Some(other) = mappings.insert(old.name.clone(), target.name.clone())
            && other != target.name
        {
            return Err(Stop::conflict(
                db.path(id.file),
                format!(
                    "Generated calls to '{}' cannot be renamed unambiguously.",
                    old.name
                ),
            )
            .into());
        }
        for (n, item) in db.unit(id.file).symbols.iter().enumerate() {
            if n as u32 == id.local
                || item.owner != db.symbol(id).owner
                || item.kind != rivo_syntax::Kind::Field
            {
                continue;
            }
            if db
                .lombok_members(SymbolId {
                    file: id.file,
                    local: n as u32,
                })
                .iter()
                .any(|other| other.role == target.role && other.name == target.name)
            {
                return Err(Stop::conflict(
                    db.path(id.file),
                    format!("Field '{}' already generates '{}'.", item.name, target.name),
                )
                .into());
            }
        }
    }
    Ok(mappings)
}
