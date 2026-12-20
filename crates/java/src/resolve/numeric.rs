//! Facts used when recovering the source form of final constants.
//! A name narrows the search only. Always bind each candidate, including
//! imported, shadowed and qualified references, against this snapshot.
use super::{Resolver, Snapshot, SymbolId};
use crate::RefId;
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Kind, UseKind};
use std::collections::HashSet;

impl Snapshot {
    // One representative per field name. Never retain the source strings,
    // candidate references or any tree-sitter nodes in the cache.
    fn hex_field_names(&self, budget: &Budget) -> Result<&[SymbolId]> {
        let cache = &self.resolution.hex_fields;
        if let Some(fields) = cache.get() {
            return Ok(fields);
        }
        let mut seen = HashSet::new();
        let mut fields = Vec::new();
        for (file, source) in self.files.iter().enumerate() {
            if file % 256 == 0 {
                budget.check()?;
            }
            for &local in source.unit.negative_hex_initializers() {
                let symbol = &source.unit.symbols[local as usize];
                if symbol.kind != Kind::Local && seen.insert(symbol.name.as_str()) {
                    fields.push(SymbolId {
                        file: file as u32,
                        local,
                    });
                }
            }
        }
        // Never publish a partial index if the request was cancelled.
        budget.check()?;
        Ok(cache.get_or_init(|| fields))
    }
}

impl Resolver<'_> {
    /// References in a single file bound to final variables with a negative
    /// hexadecimal int literal as initializer. A variable with the same value
    /// obtained by folding an expression does not qualify.
    pub fn negative_hex_references(&mut self, file: u32, budget: &Budget) -> Result<Vec<RefId>> {
        let db = self.db;
        let unit = db.unit(file);
        let locals = unit.negative_hex_initializers().iter().filter_map(|&local| {
            let declaration = &unit.symbols[local as usize];
            (declaration.kind == Kind::Local).then_some(declaration.name.as_str())
        });
        let fields = db
            .hex_field_names(budget)?
            .iter()
            .map(|&id| db.symbol(id).name.as_str());
        let mut matches = Vec::new();
        let mut seen = HashSet::new();
        for (i, name) in fields.chain(locals).enumerate() {
            if i % 128 == 0 {
                budget.check()?;
            }
            if !unit.negative_hex_initializers().is_empty() && !seen.insert(name) {
                continue;
            }
            for (j, &site) in db.file_references_named(file, name).iter().enumerate() {
                if j % 256 == 0 {
                    budget.check()?;
                }
                if db.reference(site).kind == UseKind::Value
                    && let Some(def) = self.definition(site)
                    && def.parameter.is_none()
                    && db
                        .unit(def.symbol.file)
                        .negative_hex_initializers()
                        .binary_search(&def.symbol.local)
                        .is_ok()
                {
                    matches.push(site);
                }
            }
        }
        matches.sort_unstable();
        Ok(matches)
    }
}
