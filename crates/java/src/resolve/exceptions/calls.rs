use super::{Bindings, Resolver, Ty};
use crate::{RefId, SymbolId, resolve::functional::platform};
use rivo_syntax::{Expr, Kind, UseKind};

impl Resolver<'_> {
    pub fn call_exceptions(&mut self, id: RefId) -> Option<Vec<String>> {
        let r = self.db.reference(id);
        if !matches!(r.kind, UseKind::Call | UseKind::New | UseKind::MethodRef) {
            return None;
        }
        if let Some(d) = self.definition(id) {
            let sym = self.db.symbol(d.symbol);
            if sym.kind.callable() && d.parameter.is_none() {
                return self.call_declarations(d.symbol, id);
            }
            if sym.kind.is_type() && r.kind == UseKind::New {
                // A source class may have a compiler-generated default constructor.
                let has_explicit = self
                    .db
                    .unit(d.symbol.file)
                    .symbols
                    .iter()
                    .any(|s| s.owner == Some(d.symbol.local) && s.kind == Kind::Constructor);
                return (!has_explicit && r.args.is_empty()).then(Vec::new);
            }
            return None;
        }
        if r.kind == UseKind::MethodRef {
            let inputs = self.functional_inputs(id.file, r.owner(), r.at.start)?;
            let receiver = self.receiver(id.file, r);
            if !self.platform_type(&receiver) {
                return None;
            }
            let qualified = match &r.receiver {
                Expr::Typed(_) => true,
                Expr::Ref(start) => self.db.reference_at(id.file, *start).is_some_and(|q| {
                    let qual = self.db.reference(q);
                    qual.kind == UseKind::Value
                        && self.definition(q).is_none()
                        && receiver.name.rsplit('.').next() == Some(qual.name.as_str())
                }),
                _ => false,
            };
            if !qualified {
                return self.platform_overload(id.file, &receiver, &r.name, &inputs, Some(false));
            }
            let direct = self.platform_overload(id.file, &receiver, &r.name, &inputs, Some(true));
            let unbound = inputs.split_first().and_then(|(first, rest)| {
                self.conversion_at(first, &receiver, self.db.release(id.file))?;
                self.platform_overload(id.file, &receiver, &r.name, rest, Some(false))
            });
            return match (direct, unbound) {
                (Some(a), Some(b)) if a != b => None,
                (a, b) => a.or(b),
            };
        }
        let (receiver, name) = if r.kind == UseKind::New {
            let class = match &r.receiver {
                Expr::Typed(t) => t.as_str(),
                _ => r.name.as_str(),
            };
            (
                self.ty(id.file, r.owner(), class, &Bindings::new()),
                "<init>",
            )
        } else if r.receiver == Expr::Unqualified {
            let mut imports = self
                .db
                .unit(id.file)
                .imports
                .iter()
                .filter(|i| i.is_static)
                .filter_map(|i| i.path.rsplit_once('.'))
                .filter(|(_, name)| *name == r.name.as_str() || *name == "*");
            let receiver = if let Some((owner, _)) = imports.next() {
                if imports.next().is_some() {
                    return None;
                }
                Ty::named(owner)
            } else {
                self.expr_ty(id.file, r.owner(), &Expr::This)
            };
            (receiver, r.name.as_str())
        } else {
            (self.receiver(id.file, r), r.name.as_str())
        };
        let args = self.arguments(id.file, r);
        let types = self.inherited_throws(id.file, &receiver, name, &args)?;
        if !types.is_empty()
            && let Some(bound) =
                platform::method(&receiver, name, args.len(), self.db.release(id.file))
            && bound.signature().throws.iter().any(|t| t.variable)
        {
            let map = self.project_bindings(id.file, r, &bound, &args)?;
            return bound
                .signature()
                .throws
                .iter()
                .map(|ty| {
                    let ty = platform::expand(ty, &map)?;
                    (!ty.unknown()).then(|| super::display(&ty))
                })
                .collect();
        }
        Some(types)
    }

    fn inherited_throws(
        &self,
        file: u32,
        receiver: &Ty,
        name: &str,
        args: &[Ty],
    ) -> Option<Vec<String>> {
        if self.platform_type(receiver) {
            return self.platform_throws(file, receiver, name, args);
        }
        if name == "<init>" {
            return None;
        }
        let mut result = None;
        for (class, ty, _) in self.lineage(receiver) {
            // If a project class in the hierarchy declares a method with this name and
            // compatible arity, do not fall through to a platform interface's throws clause
            // (e.g., `StrBuilder.append(...)` overriding `Appendable.append throws IOException`).
            let has_project_decl = self.db.unit(class.file).symbols.iter().any(|s| {
                s.owner == Some(class.local)
                    && s.kind == Kind::Method
                    && s.name == name
                    && (s.params.len() == args.len()
                        || (s.params.last().is_some_and(|p| p.ty.ends_with("..."))
                            && args.len() + 1 >= s.params.len()))
            });
            if has_project_decl {
                return None;
            }
            for parent in self.immediate_parents(class, &ty) {
                if !self.platform_type(&parent) || !rivo_java_se::is_platform_type(&parent.name) {
                    continue;
                }
                if let Some(types) = self.platform_throws(file, &parent, name, args) {
                    if result.as_ref().is_some_and(|other| other != &types) {
                        return None;
                    }
                    result = Some(types);
                }
            }
        }
        result.or_else(|| self.platform_throws(file, &Ty::named("Object"), name, args))
    }

    pub fn resource_exceptions(&self, owner: SymbolId, name: &str) -> Option<Vec<String>> {
        let receiver = self.ty(owner.file, Some(owner.local), name, &Bindings::new());
        if self.platform_type(&receiver) {
            return self.platform_throws(owner.file, &receiver, "close", &[]);
        }
        for (class, _, _) in self.lineage(&receiver) {
            let method = self.db.unit(class.file).symbols.iter().position(|s| {
                s.owner == Some(class.local)
                    && s.kind == Kind::Method
                    && s.name == "close"
                    && s.params.is_empty()
                    && !s.has_flag("static")
            });
            if let Some(local) = method {
                return Some(self.declared_exceptions(SymbolId {
                    file: class.file,
                    local: local as u32,
                }));
            }
        }
        self.inherited_throws(owner.file, &receiver, "close", &[])
    }

    // Overloads with different effects require a unique match. Incomplete
    // arguments are usable only if all viable declarations agree on throws.
    pub(super) fn platform_throws(
        &self,
        file: u32,
        receiver: &Ty,
        name: &str,
        args: &[Ty],
    ) -> Option<Vec<String>> {
        self.platform_overload(file, receiver, name, args, None)
    }

    fn platform_overload(
        &self,
        file: u32,
        receiver: &Ty,
        name: &str,
        args: &[Ty],
        static_only: Option<bool>,
    ) -> Option<Vec<String>> {
        self.select_api(
            self.db.release(file),
            receiver,
            name,
            args,
            static_only,
            |_, method| Some(method.exceptions().map(str::to_owned).collect()),
        )
    }
}
