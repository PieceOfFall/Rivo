use super::{Bindings, Resolver, Ty, display};
use crate::{SymbolId, resolve::functional::platform};
use rivo_syntax::Kind;

impl Resolver<'_> {
    /// The containing method's throws clause never protects a deferred body.
    pub fn functional_exceptions(&mut self, owner: SymbolId, start: u32) -> Option<Vec<String>> {
        let (target, arity) = self.functional_interface(owner.file, Some(owner.local), start)?;
        if self.platform_type(&target) {
            for view in platform::views(&target, self.db.release(owner.file)) {
                for m in &view.decl.declarations {
                    if m.is_abstract
                        && !m.is_static
                        && m.signature()?.inputs.len() == arity
                        && !matches!(m.name.as_ref(), "equals" | "hashCode" | "toString")
                    {
                        return Some(m.exceptions().map(str::to_owned).collect());
                    }
                }
            }
        }
        for (interface, ty, _) in self.lineage(&target) {
            let unit = self.db.unit(interface.file);
            if let Some(local) = unit.symbols.iter().position(|s| {
                s.kind == Kind::Method
                    && s.owner == Some(interface.local)
                    && s.params.len() == arity
                    && !["static", "private", "default"]
                        .iter()
                        .any(|v| s.has_flag(v))
                    && !matches!(s.name.as_str(), "equals" | "hashCode" | "toString")
            }) {
                return Some(self.bind_throws(
                    SymbolId {
                        file: interface.file,
                        local: local as u32,
                    },
                    &self.class_params(interface, &ty),
                ));
            }
        }
        None
    }

    pub fn overridden_contracts(&self, id: SymbolId) -> Vec<(String, Vec<String>)> {
        let method = self.db.symbol(id);
        let mut result = vec![];
        if method.kind != Kind::Method || method.has_flag("static") || method.has_flag("private") {
            return result;
        }
        let Some(owner) = self.db.owner_type(id) else {
            return result;
        };
        let actual = method
            .params
            .iter()
            .map(|p| self.ty(id.file, method.owner, &p.ty, &Bindings::new()))
            .collect::<Vec<_>>();
        let release = self.db.release(id.file);
        let ty = Ty::named(self.db.fqn(owner));
        for (base, base_ty, level) in self.lineage(&ty) {
            if level > 0 {
                for (local, s) in self.db.unit(base.file).symbols.iter().enumerate() {
                    if s.owner != Some(base.local) || s.name != method.name {
                        continue;
                    }
                    let other = SymbolId {
                        file: base.file,
                        local: local as u32,
                    };
                    if self.overrides(id, other) {
                        result.push((
                            self.db.fqn(base),
                            self.bind_throws(other, &self.class_params(base, &base_ty)),
                        ));
                    }
                }
            }
            for parent in self.immediate_parents(base, &base_ty) {
                if !self.platform_type(&parent) {
                    continue;
                }
                for mut view in platform::views(&parent, release) {
                    // Raw supertype parameters erase to the first bound.
                    // A raw Map.Entry overrides setValue(Object).
                    if view.args.is_empty() && parent.args.is_empty() {
                        for variable in &view.decl.parameters {
                            let erased = variable
                                .bounds
                                .first()
                                .and_then(|bound| platform::expand(bound, &view.args))
                                .filter(|ty| !ty.unknown())
                                .unwrap_or_else(|| Ty::named("Object"));
                            view.args.insert(variable.name.clone(), erased);
                        }
                    }
                    for m in view.decl.methods(&method.name) {
                        if m.is_static {
                            continue;
                        }
                        let Some(sig) = m.signature() else { continue };
                        if sig.inputs.len() == actual.len()
                            && sig.inputs.iter().zip(&actual).all(|(param, argument)| {
                                platform::expand(param, &view.args).as_ref() == Some(argument)
                            })
                        {
                            result.push((
                                display(&parent),
                                m.exceptions().map(str::to_owned).collect(),
                            ));
                        }
                    }
                }
            }
        }
        result
    }
}
