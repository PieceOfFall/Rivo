//! Classify declared and inherited virtual call sites in the SDK graph.
use super::{Budget, Graph, HashSet, Method, Result};

impl Graph {
    /// Resolve a symbolic receiver before testing the selected method's
    /// ancestors. Class implementations win over equally named interface
    /// methods. A direct path to an interface does not undo an override
    /// on another path (JLS 8.4.8 and 9.4.1).
    pub(in super::super) fn inherited_declaration(
        &self,
        owner: u32,
        name: u32,
        descriptor: u32,
    ) -> Option<(u32, u32)> {
        let mut pending = vec![owner];
        let mut visited = Vec::new();
        let mut interfaces = Vec::new();
        let mut object = None;
        // The separate findMethodBySignature check keeps the first
        // matching owner in preorder, even if resolution selects another.
        let mut first = None;
        while let Some(id) = pending.pop() {
            if visited.contains(&id) {
                continue;
            }
            if visited.len() == 128 {
                return None;
            }
            visited.push(id);
            let Some(class) = self.class(id) else {
                continue;
            };
            if self.declared(id, name).iter().any(|&key| {
                let method = self.methods[key as usize];
                method.virtual_method() && self.matches(method, owner, descriptor)
            }) {
                first.get_or_insert(id);
                if id == owner {
                    return Some((id, id));
                }
                if class.flags & 0x0200 != 0 {
                    interfaces.push(id);
                } else if self.text(id) == "java/lang/Object" {
                    object = Some(id);
                } else {
                    return Some((id, first?));
                }
            }
            if pending.len() + class.parents.len() > 512 {
                return None;
            }
            pending.extend(class.parents.iter().rev().copied());
        }
        let first = first?;
        match interfaces.as_slice() {
            [] => return Some((object?, first)),
            &[only] => return Some((only, first)),
            _ => {}
        }
        // Every parent has already passed the traversal bound above.
        let mut hidden = HashSet::new();
        let mut pending = interfaces.clone();
        while let Some(id) = pending.pop() {
            if let Some(class) = self.class(id) {
                for &parent in &class.parents {
                    if hidden.insert(parent) {
                        pending.push(parent);
                    }
                }
            }
        }
        let id = interfaces.into_iter().find(|id| !hidden.contains(id))?;
        Some((id, first))
    }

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

    // A sibling can inherit a declaration on the target's own parent
    // chain. A bare call to that declaration is visible to a root search,
    // but explicit calls through the sibling and its own overrides are not.
    fn inherited_base(&self, target: Method, owner: u32, bases: &HashSet<u32>) -> bool {
        if bases.contains(&owner) {
            return false;
        }
        let mut search = vec![owner];
        let mut next = 0;
        while let Some(&class) = search.get(next) {
            if bases.contains(&class) {
                return true;
            }
            if self.declared(class, target.name).iter().any(|&id| {
                let m = self.methods[id as usize];
                m.virtual_method() && self.matches(target, class, m.descriptor)
            }) {
                return false;
            }
            if let Some(info) = self.class(class) {
                for &parent in &info.parents {
                    if search.len() == 128 {
                        return false;
                    }
                    if !search.contains(&parent) {
                        search.push(parent);
                    }
                }
            }
            next += 1;
        }
        false
    }

    /// Bytecode does not distinguish a bare call from this.m(). Select
    /// only possible self calls to overrides for a Java source check.
    pub(in super::super) fn receiver_sources(
        &self,
        target: Method,
        budget: &Budget,
    ) -> Result<Vec<u32>> {
        let bases = self
            .bases(target, budget)?
            .into_iter()
            .map(|m| m.owner)
            .collect::<HashSet<_>>();
        if bases.is_empty() {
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
                && !direct.contains(&call.owner)
                && self.matches(target, call.owner, call.descriptor())
                && (types.contains(&call.owner) || self.inherited_base(target, call.owner, &bases))
            {
                owners.push(call.owner);
            }
        }
        owners.sort_unstable();
        owners.dedup();
        Ok(owners)
    }
}
