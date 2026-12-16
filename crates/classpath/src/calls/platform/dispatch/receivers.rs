//! Classify declared and inherited virtual call sites in the SDK graph.
use super::{Budget, Graph, HashSet, Method, Result};

impl Graph {
    // IDEA also searches each distinct root declaration of an override.
    // An intermediate redeclaration does not create another root.
    pub(super) fn roots(&self, bases: &[Method], budget: &Budget) -> Result<usize> {
        let owners = bases.iter().map(|m| m.owner).collect::<HashSet<_>>();
        let mut count = 0;
        'base: for &owner in &owners {
            let mut seen = HashSet::new();
            let mut pending = vec![owner];
            while let Some(next) = pending.pop() {
                budget.check()?;
                if !seen.insert(next) {
                    continue;
                }
                if let Some(class) = self.class(next) {
                    if class.parents.iter().any(|p| owners.contains(p)) {
                        continue 'base;
                    }
                    pending.extend(class.parents.iter().copied());
                }
            }
            count += 1;
        }
        Ok(count)
    }

    // The JVM member reference can name a derived receiver even when
    // the method is inherited unchanged. An actual override stops this
    // lookup for the entire branch, including its inheriting subclasses.
    pub(super) fn direct_receivers(
        &self,
        target: Method,
        types: &HashSet<u32>,
        budget: &Budget,
    ) -> Result<HashSet<u32>> {
        let mut direct = types.clone();
        if direct.len() <= 1 {
            return Ok(direct);
        }
        for (i, &key) in self.methods_named(target.name).iter().enumerate() {
            if i % 256 == 0 {
                budget.check()?;
            }
            let m = self.methods[key as usize];
            if m.owner == target.owner
                || !m.virtual_method()
                || !direct.contains(&m.owner)
                || !self.matches(target, m.owner, m.descriptor)
            {
                continue;
            }
            let mut pending = vec![m.owner];
            while let Some(next) = pending.pop() {
                budget.check()?;
                if next != target.owner && direct.remove(&next) {
                    pending.extend(self.subclasses(next));
                }
            }
        }
        Ok(direct)
    }

    /// Bytecode does not distinguish a bare call from this.m(). Select
    /// only possible self calls to overrides for a Java source check.
    pub(in super::super) fn receiver_sources(
        &self,
        target: Method,
        budget: &Budget,
    ) -> Result<Vec<u32>> {
        if self.bases(target, budget)?.is_empty() {
            return Ok(Vec::new());
        }
        let types = self.subtypes(target, budget)?;
        let direct = self.direct_receivers(target, &types, budget)?;
        let mut owners = Vec::new();
        for (i, call) in self.invoking(target.name).iter().enumerate() {
            if i % 256 == 0 {
                budget.check()?;
            }
            let caller = self.methods[call.caller as usize];
            if !call.special()
                && call.owner == caller.owner
                && types.contains(&call.owner)
                && !direct.contains(&call.owner)
                && self.matches(target, call.owner, call.descriptor())
            {
                owners.push(call.owner);
            }
        }
        owners.sort_unstable();
        owners.dedup();
        Ok(owners)
    }
}
