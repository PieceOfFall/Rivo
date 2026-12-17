//! Provider lookup and the owner scan work on declarations. Invocation
//! binding, accessibility and argument conversion have no role in either.
use super::{Budget, Element, Kind, Resolver, Result, Snapshot, SymbolId, variants};

impl Resolver<'_> {
    pub(super) fn qualified_element(
        &self,
        variant: &str,
        budget: &Budget,
    ) -> Result<Option<SymbolId>> {
        let db = self.db;
        if let Some(id) = db.provider_type(variant) {
            return Ok(Some(id));
        }
        let Some((owner, member)) = variant.split_once('#') else {
            return Ok(None);
        };
        let Some(class) = db.provider_type(owner) else {
            return Ok(None);
        };
        let name = variants::head(member);
        let parameters = &member[name.len()..];
        let mut selected = None;
        for (i, item) in db.unit(class.file).symbols.iter().enumerate() {
            if i.is_multiple_of(256) {
                budget.check()?;
            }
            if item.owner != Some(class.local) || item.name != name {
                continue;
            }
            let id = SymbolId {
                file: class.file,
                local: i as u32,
            };
            // JavaQualifiedNameProvider resolves a field before *any* method.
            if matches!(item.kind, Kind::Field | Kind::Constant) {
                return Ok(Some(id));
            }
            if selected.is_none()
                && item.kind.callable()
                && (parameters.is_empty() || parameters == self.provider_parameters(id))
            {
                selected = Some(id);
            }
        }
        Ok(selected)
    }
}

impl Snapshot {
    fn provider_type(&self, name: &str) -> Option<SymbolId> {
        self.types_named(name)
            .iter()
            .copied()
            .find(|&id| !self.unit(id.file).is_local_type(id.local) && self.has_callable_name(id))
    }

    fn lookup_type_name(&self, id: SymbolId) -> String {
        if !self.has_callable_name(id) || self.unit(id.file).is_local_type(id.local) {
            self.symbol(id).name.clone()
        } else {
            self.fqn(id)
        }
    }

    /// The class model may return a local class whose long name is its
    /// simple name. A PSI-qualified class must match its whole package.
    pub(super) fn type_candidates(&self, name: &str, budget: &Budget) -> Result<Vec<SymbolId>> {
        let mut result = Vec::new();
        let simple = name.rsplit('.').next().unwrap_or_default();
        for (n, &id) in self.named(simple).iter().enumerate() {
            if n.is_multiple_of(256) {
                budget.check()?;
            }
            if self.symbol(id).kind.is_type() && self.lookup_type_name(id) == name {
                result.push(id);
                if result.len() == super::MAX_HITS {
                    break;
                }
            }
        }
        Ok(result)
    }

    pub(super) fn descendants(
        &self,
        root: SymbolId,
        member: &str,
        budget: &Budget,
        accept: &mut impl FnMut(Element),
    ) -> Result<()> {
        // Java declarations are stored in preorder. A field or an enum
        // constant can own an anonymous implementation, so every visited
        // declaration participates in reachability, even the non-callables.
        let end = self
            .unit(root.file)
            .owner_position(self.symbol(root).at.start)
            .map(|start| start.saturating_add(rivo_syntax::OWNER_VISIT_LIMIT));
        let mut pending = vec![root];
        let mut expanded = std::collections::HashSet::new();
        let mut visited = 0;
        while let Some(class) = pending.pop() {
            budget.check()?;
            if !expanded.insert(class) {
                continue;
            }
            let unit = self.unit(class.file);
            let within = |at| {
                class.file != root.file
                    || end.is_none_or(|until| {
                        unit.owner_position(at)
                            .is_none_or(|position| position < until)
                    })
            };
            let mut nested = std::collections::HashSet::from([class.local]);
            for (index, symbol) in unit.symbols.iter().enumerate().skip(class.local as usize) {
                if index.is_multiple_of(128) {
                    budget.check()?;
                }
                let local = index as u32;
                if local != class.local
                    && !symbol.owner.is_some_and(|owner| nested.contains(&owner))
                {
                    continue;
                }
                visited += 1;
                if visited > rivo_syntax::OWNER_VISIT_LIMIT || !within(symbol.at.start) {
                    return Ok(());
                }
                nested.insert(local);
                let id = SymbolId {
                    file: class.file,
                    local,
                };
                if id != root && symbol.name == member {
                    accept(Element::Declaration(id));
                }
                if symbol.kind.callable() {
                    for (index, parameter) in symbol.params.iter().enumerate() {
                        if parameter.name == member && within(parameter.at.start) {
                            accept(Element::Parameter(id, index));
                        }
                    }
                }
            }
            // ClsClassImpl visits its own methods before its member classes.
            // Link only InnerClasses records for this owner in this archive.
            if let Some((jar, _)) = self.path(class.file).split_once("!/") {
                for name in unit.binary_inners.iter().rev() {
                    if let Some(&id) = self.types_named(name).iter().find(|candidate| {
                        self.path(candidate.file)
                            .split_once("!/")
                            .is_some_and(|(other, _)| other == jar)
                    }) {
                        pending.push(id);
                    }
                }
            }
        }
        Ok(())
    }
}
