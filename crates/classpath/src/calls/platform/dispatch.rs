//! Dispatch is based on declared JVM types, including specialized bridges.
//! Outgoing SDK nodes expose overrides. Compiled bodies are searched only
//! in reverse, in the same way as the IDE's reference index.
mod receivers;
use super::graph::{Graph, Method};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::Direction;
use rivo_java_se::descriptor;
use std::collections::{HashSet, VecDeque};

impl Graph {
    pub(super) fn subtypes(&self, target: Method, budget: &Budget) -> Result<HashSet<u32>> {
        let mut seen = HashSet::from([target.owner]);
        if !target.virtual_method()
            || self
                .class(target.owner)
                .is_some_and(|c| c.flags & 0x10 != 0)
        {
            return Ok(seen);
        }
        let mut pending = VecDeque::from([target.owner]);
        while let Some(owner) = pending.pop_front() {
            budget.check()?;
            for child in self.subclasses(owner) {
                if seen.insert(child) {
                    pending.push_back(child);
                }
            }
        }
        Ok(seen)
    }

    fn matches(&self, target: Method, owner: u32, descriptor: u32) -> bool {
        target.descriptor == descriptor
            || (target.virtual_method()
                && (descriptor::parameters(self.text(descriptor))
                    == descriptor::parameters(self.text(target.descriptor))
                    || self.bridges.get(&(owner, target.name, target.descriptor))
                        == Some(&descriptor)))
    }

    fn bases(&self, target: Method, budget: &Budget) -> Result<Vec<Method>> {
        if !target.virtual_method() || self.text(target.name).starts_with('<') {
            return Ok(Vec::new());
        }
        let mut pending = VecDeque::from([target.owner]);
        let mut parents = HashSet::new();
        while let Some(owner) = pending.pop_front() {
            budget.check()?;
            if let Some(class) = self.class(owner) {
                for &parent in &class.parents {
                    if parents.insert(parent) {
                        pending.push_back(parent);
                    }
                }
            }
        }
        let mut bases = Vec::new();
        for &key in self.methods_named(target.name) {
            let m = self.methods[key as usize];
            if parents.contains(&m.owner)
                && m.virtual_method()
                && self.matches(m, target.owner, target.descriptor)
            {
                bases.push(m);
            }
        }
        Ok(bases)
    }

    fn implementations(
        &self,
        target: Method,
        types: &HashSet<u32>,
        budget: &Budget,
        mut add: impl FnMut(u32) -> Result<()>,
    ) -> Result<()> {
        let mut inherited = std::collections::HashMap::new();
        let mut direct = HashSet::new();
        for (i, &key) in self.methods_named(target.name).iter().enumerate() {
            if i % 256 == 0 {
                budget.check()?;
            }
            let m = self.methods[key as usize];
            if m.owner == target.owner
                || !m.virtual_method()
                || !self.matches(target, m.owner, m.descriptor)
            {
                continue;
            }
            if types.contains(&m.owner) {
                direct.insert(m.owner);
                add(key)?;
            } else if m.flags & 1 != 0 {
                inherited.insert(m.owner, key);
            }
        }
        if !self
            .class(target.owner)
            .is_some_and(|c| c.flags & 0x0200 != 0)
            || inherited.is_empty()
        {
            return Ok(());
        }
        // An interface can first be implemented by a subclass that uses
        // an inherited public method. Its declaring superclass need not
        // explicitly mention the interface (e.g. List and AbstractCollection).
        let mut found = std::collections::BTreeSet::new();
        for &child in types {
            if child == target.owner || direct.contains(&child) {
                continue;
            }
            budget.check()?;
            let mut name = child;
            for _ in 0..128 {
                let Some(class) = self.class(name).filter(|c| c.flags & 0x0200 == 0) else {
                    break;
                };
                let Some(&parent) = class.parents.first() else {
                    break;
                };
                if types.contains(&parent) {
                    break;
                }
                if let Some(&key) = inherited.get(&parent) {
                    found.insert(key);
                    break;
                }
                name = parent;
            }
        }
        for key in found {
            add(key)?;
        }
        Ok(())
    }

    pub(super) fn contract(
        &self,
        target: Method,
        budget: &Budget,
        mut add: impl FnMut(u32) -> Result<()>,
    ) -> Result<()> {
        self.references(target, budget, &mut add)?;
        for (i, site) in self.invoking(target.name).iter().enumerate() {
            if i % 256 == 0 {
                budget.check()?;
            }
            if !site.special()
                && site.owner == target.owner
                && self.matches(target, site.owner, site.descriptor())
            {
                add(site.caller)?;
            }
        }
        Ok(())
    }

    fn references(
        &self,
        target: Method,
        budget: &Budget,
        mut add: impl FnMut(u32) -> Result<()>,
    ) -> Result<()> {
        let Some(parameters) = descriptor::parameters(self.text(target.descriptor)) else {
            return Ok(());
        };
        for (i, site) in self.looking_up(target.name).iter().enumerate() {
            if i % 256 == 0 {
                budget.check()?;
            }
            if site.owner == target.owner
                && (site.declared || target.flags & 1 != 0)
                && self.text(site.parameters) == parameters
            {
                add(site.caller)?;
            }
        }
        Ok(())
    }

    pub(super) fn visit(
        &self,
        key: u32,
        direction: Direction,
        budget: &Budget,
        mut add: impl FnMut(u32) -> Result<()>,
    ) -> Result<()> {
        let target = self.methods[key as usize];
        if direction == Direction::Outgoing
            && (!target.virtual_method()
                || target.flags & 0x10 != 0
                || self.text(target.name).starts_with('<'))
        {
            return Ok(());
        }
        let types = self.subtypes(target, budget)?;
        if direction == Direction::Outgoing {
            return self.implementations(target, &types, budget, add);
        }
        let bases = self.bases(target, budget)?;
        let roots = self.roots(&bases, budget)?;
        let direct = if roots == 0 {
            HashSet::new()
        } else {
            self.direct_receivers(target, &types, budget)?
        };
        self.references(target, budget, &mut add)?;
        for &base in &bases {
            self.references(base, budget, &mut add)?;
        }
        for (i, site) in self.invoking(target.name).iter().enumerate() {
            if i % 256 == 0 {
                budget.check()?;
            }
            if types.contains(&site.owner) && self.matches(target, site.owner, site.descriptor()) {
                add(site.caller)?;
                // A super call is direct on its selected declaration but
                // cannot dispatch back to the caller's own override below.
                if direct.contains(&site.owner) {
                    for _ in 0..roots {
                        add(site.caller)?;
                    }
                }
            } else if !site.special()
                && bases.iter().any(|&m| {
                    site.owner == m.owner && self.matches(m, site.owner, site.descriptor())
                })
            {
                add(site.caller)?;
            }
        }
        Ok(())
    }
}
