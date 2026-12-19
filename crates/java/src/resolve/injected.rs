//! Java snippets live in a separate PSI file. Bind them in an isolated
//! source view with the package, imports and lexical class of their host.
//! Do not publish example declarations or calls to the project index.
use super::Resolver;
use crate::{RefId, SymbolId};
use anyhow::Result;
use parking_lot::Mutex;
use rivo_core::Budget;
use rivo_syntax::{Expr, Kind, Lang, UseKind, javadoc::DocReference};
use std::{collections::HashMap, sync::Arc};

const MAX_EXAMPLES: usize = 512;
const MAX_TARGETS: usize = 128;

#[derive(Default)]
pub(super) struct InjectedCache(Mutex<HashMap<(u32, u32), Arc<[SymbolId]>>>);

impl Resolver<'_> {
    pub(super) fn snippet_uses(
        &self,
        file: u32,
        reference: &DocReference,
        target: SymbolId,
        budget: &Budget,
    ) -> Result<bool> {
        let cache = &self.db.resolution.injected.0;
        let key = (file, reference.start);
        let matches = |id: &SymbolId| *id == target || self.overrides(*id, target);
        let cached = cache.lock().get(&key).cloned();
        if let Some(ids) = cached {
            return Ok(ids.iter().any(matches));
        }
        let ids = self.snippet_targets(file, reference, budget)?;
        let used = ids.iter().any(matches);
        if ids.len() <= MAX_TARGETS {
            let mut state = cache.lock();
            if state.len() < MAX_EXAMPLES {
                state.insert(key, ids.into());
            }
        }
        Ok(used)
    }

    fn snippet_targets(
        &self,
        file: u32,
        reference: &DocReference,
        budget: &Budget,
    ) -> Result<Vec<SymbolId>> {
        let host = self.db.unit(file);
        // Parse a statement list in the same Java grammar as ordinary methods.
        // The shell is only a parser context. Its symbols are never indexed.
        let source = format!(
            "class Fragment {{ void example() {{\n{}\n}} }}",
            reference.text
        );
        let mut unit = rivo_syntax::parse(Lang::Java, &source, budget)?;
        unit.package = host.package.clone();
        let mut imports = host.imports.clone();
        imports.append(&mut unit.imports);
        unit.imports = imports;
        if let Some(scope) = host.enclosing_type(reference.context) {
            let fqn = host.fqn(scope);
            unit.symbols[0].name = fqn
                .strip_prefix(&format!("{}.", host.package))
                .unwrap_or(&fqn)
                .to_owned();
            unit.symbols[0].type_params = host.symbols[scope].type_params.clone();
        }
        let (view, fragment) = self.db.with_injection(file, unit, budget)?;
        let mut resolver = Resolver::new(&view);
        let mut targets = Vec::new();
        for (index, reference) in view.unit(fragment).refs.iter().enumerate() {
            if index.is_multiple_of(64) {
                budget.check()?;
            }
            let site = RefId {
                file: fragment,
                local: index as u32,
            };
            let binding = resolver.resolve(site);
            let id = if let Some(def) = binding.def {
                def.symbol
            } else if reference.kind == UseKind::Call
                && binding.ambiguous.is_empty()
                && let Some(id) = resolver.unique_method(site)
            {
                id
            } else {
                continue;
            };
            if id.file != fragment {
                targets.push(id);
                if view.symbol(id).kind == Kind::Constructor
                    && let Some(owner) = view.owner_type(id)
                {
                    targets.push(owner);
                }
            }
        }
        targets.sort_unstable();
        targets.dedup();
        Ok(targets)
    }

    /// JavaMethodsConflictResolver returns a sole candidate before it tests
    /// arity. This is a navigation reference, not proof of a legal invocation.
    fn unique_method(&mut self, site: RefId) -> Option<SymbolId> {
        let reference = self.db.reference(site);
        let ty = if reference.receiver == Expr::Unqualified {
            self.expr_ty(site.file, reference.owner(), &Expr::This)
        } else {
            self.receiver(site.file, reference)
        };
        let named = self.db.named(&reference.name);
        let mut target = None;
        for (owner, _, level) in self.lineage(&ty) {
            let first = named.partition_point(|id| id.file < owner.file);
            for &id in named[first..].iter().take_while(|id| id.file == owner.file) {
                let s = self.db.symbol(id);
                if s.kind == Kind::Method
                    && s.owner == Some(owner.local)
                    && !(level > 0 && s.has_flag("private"))
                {
                    if target.is_some_and(|other| self.overrides(other, id)) {
                        continue;
                    }
                    if target.replace(id).is_some() {
                        return None;
                    }
                }
            }
        }
        target
    }
}
