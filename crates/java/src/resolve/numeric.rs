//! Facts used when recovering the source form of final constants.
//! A name narrows the search only. Always bind each candidate, including
//! imported, shadowed and qualified references, against this snapshot.
use super::{Resolver, Snapshot, SymbolId};
use crate::RefId;
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Kind, UseKind};
use std::collections::{BTreeMap, BTreeSet};

impl Snapshot {
    // One representative per referenced field name, sorted by spelling.
    // The snapshot owns both postings and declarations. Retain only IDs.
    fn hex_field_names(&self, budget: &Budget) -> Result<&[SymbolId]> {
        let cache = &self.resolution.hex_fields;
        if let Some(fields) = cache.get() {
            return Ok(fields);
        }
        let mut by_name = BTreeMap::new();
        for (file, source) in self.files.iter().enumerate() {
            if file % 256 == 0 {
                budget.check()?;
            }
            for (i, &local) in source.unit.negative_hex_initializers().iter().enumerate() {
                if i % 256 == 0 {
                    budget.check()?;
                }
                let symbol = &source.unit.symbols[local as usize];
                if symbol.kind != Kind::Local && !self.references_named(&symbol.name).is_empty() {
                    by_name.entry(symbol.name.as_str()).or_insert(SymbolId {
                        file: file as u32,
                        local,
                    });
                }
            }
        }
        let fields = by_name.into_values().collect();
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
        budget.check()?;
        let db = self.db;
        let unit = db.unit(file);
        if unit.refs.is_empty() {
            return Ok(Vec::new());
        }
        let fields = db.hex_field_names(budget)?;
        let field_name = |&id: &SymbolId| db.symbol(id).name.as_str();
        let has_field = |name: &str| {
            fields
                .binary_search_by(|id| field_name(id).cmp(name))
                .is_ok()
        };
        let mut locals = BTreeSet::new();
        for (i, &local) in unit.negative_hex_initializers().iter().enumerate() {
            if i % 256 == 0 {
                budget.check()?;
            }
            let symbol = &unit.symbols[local as usize];
            if symbol.kind == Kind::Local && !has_field(&symbol.name) {
                locals.insert(symbol.name.as_str());
            }
        }

        // Both routes visit the same value references once. If the project
        // has many more candidate names than this file has references, avoid
        // a postings lookup for every unrelated field in every file.
        let mut matches = Vec::new();
        if fields.len() + locals.len() > unit.refs.len() {
            for (local, reference) in unit.refs.iter().enumerate() {
                if local % 256 == 0 {
                    budget.check()?;
                }
                let name = reference.name.as_str();
                if reference.kind == UseKind::Value && (has_field(name) || locals.contains(name)) {
                    let site = RefId {
                        file,
                        local: local as u32,
                    };
                    if self.bound_to_negative_hex(site) {
                        matches.push(site);
                    }
                }
            }
        } else {
            let names = fields.iter().map(field_name).chain(locals);
            for (i, name) in names.enumerate() {
                if i % 128 == 0 {
                    budget.check()?;
                }
                for (j, &site) in db.file_references_named(file, name).iter().enumerate() {
                    if j % 256 == 0 {
                        budget.check()?;
                    }
                    if db.reference(site).kind == UseKind::Value && self.bound_to_negative_hex(site)
                    {
                        matches.push(site);
                    }
                }
            }
            matches.sort_unstable();
        }
        Ok(matches)
    }

    fn bound_to_negative_hex(&mut self, site: RefId) -> bool {
        self.definition(site).is_some_and(|def| {
            def.parameter.is_none()
                && self
                    .db
                    .unit(def.symbol.file)
                    .negative_hex_initializers()
                    .binary_search(&def.symbol.local)
                    .is_ok()
        })
    }
}
