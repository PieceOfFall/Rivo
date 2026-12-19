//! Java method visibility in choose-by-name is determined by the parent
//! signatures in scope. A generated bridge can carry the erased signature
//! of the contract even when the declared parameter is more specific.
use super::{Budget, Catalog, Location, Result, SymbolSearch};
use crate::classfile::{self, Header, Member, code::Instructions, view::Details};
use anyhow::ensure;
use rivo_java_se::descriptor;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

/// A common unqualified name can visit the same ancestor from thousands of
/// classes. Keep only the bytes (or a confirmed miss) in this search. The
/// declaring root and JAR entry remain part of the key. Each inheritance
/// walk still pays its original byte budget and checks its own descriptors.
#[derive(Default)]
pub(super) struct Parents {
    entries: HashMap<Location, Option<Rc<Vec<u8>>>>,
    bytes: usize,
}

impl Parents {
    fn read(
        &mut self,
        catalog: &Catalog,
        location: &Location,
        budget: &Budget,
    ) -> Result<Option<Rc<Vec<u8>>>> {
        budget.check()?;
        if let Some(cached) = self.entries.get(location) {
            return Ok(cached.clone());
        }
        let data = catalog.archives.optional(location, budget)?.map(Rc::new);
        let cost = location.entry.len() + data.as_ref().map_or(0, |bytes| bytes.capacity());
        if self.entries.len() < 512 && self.bytes + cost <= 4 << 20 {
            self.entries.insert(location.clone(), data.clone());
            self.bytes += cost;
        }
        Ok(data)
    }
}

fn bridge_to(bridge: &[u8], pool: &Details<'_>, owner: &str, target: &Member<'_>) -> bool {
    Instructions::new(bridge).any(|(_, op, index)| {
        matches!(op, 0xb6..=0xb9)
            && pool.method(index) == Some((owner, target.name, target.descriptor))
    })
}

pub(super) struct Hierarchy<'a, 'b> {
    pub header: &'a Header<'b>,
    pub members: &'a [Member<'b>],
    pub info: &'a Details<'b>,
    pub location: &'a Location,
}

impl Hierarchy<'_, '_> {
    pub fn inherited(
        &self,
        db: &Catalog,
        member: &Member<'_>,
        cache: &mut Parents,
        query: &SymbolSearch<'_>,
        budget: &Budget,
    ) -> Result<bool> {
        if !query.collapse_overrides() || member.flags & 0x000a != 0 {
            return Ok(false);
        }
        let Some(sig) = descriptor::parameters(member.descriptor) else {
            return Ok(false);
        };
        let mut signatures = vec![sig];
        for (item, code) in self.members.iter().zip(&self.info.members) {
            if item.flags & 0x0040 != 0
                && item.name == member.name
                && let Some(code) = code.linear_code()
                && bridge_to(code, self.info, self.header.name, member)
                && let Some(params) = descriptor::parameters(item.descriptor)
            {
                signatures.push(params);
            }
        }
        let prefix = self
            .location
            .entry
            .strip_suffix(".class")
            .and_then(|s| s.strip_suffix(self.header.name))
            .unwrap_or("");
        let mut parents: Vec<_> = self
            .header
            .parents
            .iter()
            .copied()
            .map(str::to_owned)
            .collect();
        let mut seen = HashSet::new();
        let mut bytes = 0;
        while let Some(parent) = parents.pop() {
            budget.check()?;
            if !seen.insert(parent.clone()) {
                continue;
            }
            ensure!(
                seen.len() <= 1024 && parents.len() <= 4096,
                "Too many supertypes"
            );
            let class = parent.replace(['/', '$'], ".");
            let loc = Location {
                root: self.location.root,
                entry: format!("{prefix}{parent}.class"),
            };
            let data = match cache.read(db, &loc, budget)? {
                Some(data) => data,
                None => {
                    let Some(other) = db.get(&class).and_then(|p| {
                        if p.binary() {
                            Some(p.clone())
                        } else {
                            db.indexed_binary(&class, p)
                        }
                    }) else {
                        continue;
                    };
                    let Some(data) = cache.read(db, &other, budget)? else {
                        continue;
                    };
                    data
                }
            };
            bytes += data.len();
            ensure!(bytes <= 16 << 20, "Supertype search exceeds limit");
            let mut matched = false;
            let header = classfile::declarations(&data, |item| {
                if item.name == member.name
                    && item.flags & 0x000a == 0
                    && let Some(params) = descriptor::parameters(item.descriptor)
                    && signatures.contains(&params)
                {
                    matched = true;
                }
            })?;
            if header.name != parent {
                continue;
            }
            if matched && query.accepts_member_owner(&class, member.name) {
                return Ok(true);
            }
            parents.extend(header.parents.into_iter().map(str::to_owned));
        }
        Ok(false)
    }
}
