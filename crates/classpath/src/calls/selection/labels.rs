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
        let loc = if catalog.archives.roots[loc.root].sdk() {
            catalog.attached_location(&name, loc, lookup.budget)?
        } else if method.source.is_some() {
            let Some(source) = binary.binary_source.as_deref().and_then(|n| catalog.get(n)) else {
                return Ok(None);
            };
            source.clone()
        } else {
            // No matching Java declaration. A compact index still needs
            // the complete binary when this is the selected root.
            if !self.compact {
                return Ok(None);
            }
            catalog.indexed_binary(&name, &loc).unwrap_or(loc)
        };
        if self.current.as_ref().is_none_or(|(prev, _)| prev != &loc) {
            let Some(source) = catalog.call_declaration(
                lookup.project,
                &name,
                loc.clone(),
                Some(lookup.query),
                lookup.budget,
            )?
            else {
                return Ok(None);
            };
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
        if let Some(local) = method.source {
            return Ok(Some((source, SymbolId { file: 0, local })));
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
