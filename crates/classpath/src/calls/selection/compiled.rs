//! Resolve a compiled owner's visible declarations, then project only those
//! declarations onto the query's source attachments. Attached source order,
//! bodies and comments cannot change the compiled visit window.
use super::{Candidates, Catalog, Location, MAX_BYTES};
use crate::{classfile::owner::Walk, declarations::MAX_ENTRY, source_signature::Signatures};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{CallQuery, Snapshot, SymbolId};
use rivo_syntax::Kind;
use std::collections::HashMap;

pub(super) fn lookup(
    catalog: &Catalog,
    project: &Snapshot,
    query: &CallQuery<'_>,
    budget: &Budget,
) -> Result<Option<Walk>> {
    let Some((owner, _)) = query.descendant_request() else {
        return Ok(None);
    };
    if !project.types_named(owner).is_empty() {
        return Ok(None);
    }
    let Some(location) = catalog.location(owner) else {
        return Ok(None);
    };
    let binary = if location.binary() {
        location
    } else if let Some(class) = catalog.indexed_binary(owner, &location) {
        class
    } else {
        return Ok(None);
    };
    let Some(stem) = binary.entry.strip_suffix(".class") else {
        return Ok(None);
    };
    let Some((prefix, root)) = stem.split_at_checked(stem.len().saturating_sub(owner.len())) else {
        return Ok(None);
    };
    if root.replace(['/', '$'], ".") != owner {
        return Ok(None);
    }
    let mut bytes = 0u64;
    Walk::read(root, budget, |name| {
        let loc = Location {
            root: binary.root,
            entry: format!("{prefix}{name}.class"),
        };
        let result = catalog.archives.optional(&loc, budget)?;
        if let Some(data) = &result {
            bytes += data.len() as u64;
            ensure!(
                data.len() as u64 <= MAX_ENTRY && bytes <= MAX_BYTES,
                "Compiled owner exceeds declaration budget"
            );
        }
        Ok(result)
    })
}

impl Walk {
    pub(super) fn load_candidates(
        &self,
        names: &mut Candidates,
        catalog: &Catalog,
        project: &Project,
        query: &CallQuery<'_>,
        budget: &Budget,
    ) -> Result<()> {
        let Some((_, member)) = query.descendant_request() else {
            return Ok(());
        };
        for class in &self.classes {
            let simple = class.name.rsplit('.').next().unwrap_or(&class.name);
            if class.methods.iter().any(|method| {
                if method.name == "<init>" {
                    simple == member
                } else {
                    method.name == member
                }
            }) {
                names.add(catalog, project, &class.name, Some(query), budget)?;
            }
        }
        Ok(())
    }

    pub(super) fn bind(
        &self,
        catalog: &Catalog,
        db: &Snapshot,
        query: &mut CallQuery<'_>,
        budget: &Budget,
    ) -> Result<()> {
        let Some((_, member)) = query.descendant_request() else {
            return Ok(());
        };
        let mut result = Vec::new();
        for class in &self.classes {
            budget.check()?;
            let Some(&owner) = db
                .types_named(&class.name)
                .iter()
                .find(|id| db.path(id.file).contains("!/"))
            else {
                continue;
            };
            let unit = db.unit(owner.file);
            let signatures = Signatures::new(catalog, unit);
            let mut declarations = HashMap::<&str, Vec<_>>::new();
            for (index, symbol) in unit.symbols.iter().enumerate() {
                if symbol.owner != Some(owner.local) || !symbol.kind.callable() {
                    continue;
                }
                if symbol.name != member && !symbol.params.iter().any(|p| p.name == member) {
                    continue;
                }
                let name = if symbol.kind == Kind::Constructor {
                    "<init>"
                } else {
                    &symbol.name
                };
                declarations.entry(name).or_default().push((
                    SymbolId {
                        file: owner.file,
                        local: index as u32,
                    },
                    symbol,
                ));
            }
            for method in &class.methods {
                let Some(choices) = declarations.get(method.name.as_str()) else {
                    continue;
                };
                for &(id, symbol) in choices {
                    if !signatures.matches(symbol, &method.descriptor) {
                        continue;
                    }
                    if symbol.name == member {
                        result.push((id, None));
                    }
                    for (index, p) in symbol.params.iter().take(method.parameters).enumerate() {
                        if p.name == member {
                            result.push((id, Some(index)));
                        }
                    }
                }
            }
        }
        query.compiled_descendants(result);
        Ok(())
    }
}
