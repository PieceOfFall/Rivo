//! Match a JVM method to its declaration in an attached source archive.
//! Keep one file across adjacent overloads. Absent matches
//! retain the class-file presentation.
use super::{Location, Lookup, MAX_READ, Result, Snapshot, SymbolId};
use crate::source_signature::Signatures;
use anyhow::ensure;

#[derive(Default)]
pub(super) struct Labels {
    current: Option<(Location, Snapshot)>,
    bytes: u64,
    compact: bool,
}

impl Labels {
    pub(super) fn compact() -> Self {
        Self {
            compact: true,
            ..Self::default()
        }
    }

    pub(super) fn declaration(
        &mut self,
        lookup: &Lookup<'_>,
        scope: &Snapshot,
        id: SymbolId,
    ) -> Result<Option<(&Snapshot, SymbolId)>> {
        lookup.budget.check()?;
        if !scope.path(id.file).ends_with(".class") {
            return Ok(None);
        }
        let catalog = lookup.catalog;
        let binary = scope.unit(id.file);
        let Some(method) = binary.binary_method(id.local) else {
            return Ok(None);
        };
        let descriptor = &method.descriptor;
        let name = binary.fqn(0);
        let Some(loc) = catalog.location(&name) else {
            return Ok(None);
        };
        let sdk = catalog.archives.roots[loc.root].sdk();
        let loc = if sdk {
            catalog.attached_location(&name, loc, lookup.budget)?
        } else {
            // A source mirror supplies a navigation element, never the
            // class used for dispatch. Only compact candidates need the
            // rest of their class loaded after selection.
            if !self.compact {
                return Ok(None);
            }
            let Some(binary) = catalog.indexed_binary(&name, &loc) else {
                return Ok(None);
            };
            binary
        };
        if self.current.as_ref().is_none_or(|(prev, _)| prev != &loc) {
            let Some(mut source) = catalog.call_declaration(
                lookup.project,
                &name,
                loc.clone(),
                Some(lookup.query),
                lookup.budget,
            )?
            else {
                return Ok(None);
            };
            if !sdk {
                catalog.bind_mirror(
                    lookup.project,
                    &name,
                    &mut source,
                    &mut self.bytes,
                    lookup.budget,
                )?;
            }
            self.bytes += source.bytes;
            ensure!(
                self.bytes <= MAX_READ,
                "Call hierarchy presentation read limit exceeded"
            );
            self.current = Some((loc, Snapshot::for_navigation(vec![source], lookup.budget)?));
        }
        let Some((_, source)) = &self.current else {
            return Ok(None);
        };
        if !sdk {
            let full = source.unit(0);
            let selected = scope.symbol(id);
            let hit = full.binary_methods.iter().find(|m| {
                let s = &full.symbols[m.local as usize];
                s.kind == selected.kind && s.name == selected.name && m.descriptor == *descriptor
            });
            return Ok(hit.map(|m| {
                (
                    source,
                    SymbolId {
                        file: 0,
                        local: m.local,
                    },
                )
            }));
        }
        let signatures =
            Signatures::new(catalog, source.unit(0)).with_version(binary.binary_version);
        let mut method = None;
        for (i, &candidate) in source.named(&scope.symbol(id).name).iter().enumerate() {
            if i % 128 == 0 {
                lookup.budget.check()?;
            }
            if source.symbol(candidate).kind == scope.symbol(id).kind
                && source
                    .owner_type(candidate)
                    .is_some_and(|owner| source.fqn(owner) == name)
                && signatures.matches(source.symbol(candidate), descriptor)
            {
                method = Some(candidate);
                break;
            }
        }
        Ok(method.map(|m| (source, m)))
    }
}
