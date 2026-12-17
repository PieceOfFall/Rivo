//! Symbol navigation asks whether a matching super method is visible in
//! this particular search scope. Resolving a platform type alone is not
//! evidence that its declarations belong to the scope.
use super::{Bindings, Resolver, Ty, functional::platform};
use crate::SymbolId;
use rivo_java_se::generics;
use rivo_syntax::{Kind, Lang};

impl platform::View {
    /// Compare parameter types after substituting the parent's type
    /// arguments. A raw type erases each variable to its first bound.
    pub(super) fn overridden<'a>(
        &'a mut self,
        name: &'a str,
        actual: &'a [Ty],
        raw: bool,
    ) -> impl Iterator<Item = &'a generics::Method> {
        if raw && self.args.is_empty() {
            for variable in &self.decl.parameters {
                let erased = variable
                    .bounds
                    .first()
                    .and_then(|bound| platform::expand(bound, &self.args))
                    .filter(|ty| !ty.unknown())
                    .unwrap_or_else(|| Ty::named("Object"));
                self.args.insert(variable.name.clone(), erased);
            }
        }
        let args = &self.args;
        self.decl.methods(name).filter(move |m| {
            !m.is_static
                && m.signature().is_some_and(|sig| {
                    sig.inputs.len() == actual.len()
                        && sig.inputs.iter().zip(actual).all(|(param, argument)| {
                            platform::expand(param, args).as_ref() == Some(argument)
                        })
                })
        })
    }
}

impl Resolver<'_> {
    pub(crate) fn has_navigation_super(
        &self,
        id: SymbolId,
        in_scope: impl Fn(SymbolId) -> bool,
        matches: impl Fn(&str) -> bool,
    ) -> bool {
        let method = self.db.symbol(id);
        if method.kind != Kind::Method || method.has_flag("static") || method.has_flag("private") {
            return false;
        }
        if self.has_matching_override_base(id, |base| in_scope(base) && matches(&self.db.fqn(base)))
        {
            return true;
        }
        let (Some(known), Some(owner)) = (self.catalog, self.db.owner_type(id)) else {
            return false;
        };
        if self.db.unit(id.file).lang != Lang::Java {
            return false;
        }
        let release = self.db.release(id.file);
        let actual = std::cell::OnceCell::new();
        let visible = |mut view: platform::View, raw| {
            if !known(&view.name) || view.decl.methods(&method.name).next().is_none() {
                return false;
            }
            let params = actual.get_or_init(|| {
                method
                    .params
                    .iter()
                    .map(|p| self.ty(id.file, method.owner, &p.ty, &Bindings::new()))
                    .collect::<Vec<_>>()
            });
            matches(&format!("{}.{}", view.name, method.name))
                && view.overridden(&method.name, params, raw).next().is_some()
        };
        // PsiClassImplUtil.getSuperTypes inserts Object when there is no
        // extends list, including for an interface. Follow the owner chain
        // through project declarations and the platform with the same rule.
        for (base, ty, _) in self.lineage(&self.declaration_type(owner)) {
            let parents = self.immediate_parents(base, &ty);
            let mut resolved = false;
            for parent in &parents {
                if self.class(parent).is_some() {
                    resolved = true;
                }
                if !self.platform_type(parent) {
                    continue;
                }
                for view in platform::member_views(parent, release) {
                    resolved |= known(&view.name);
                    if visible(view, parent.args.is_empty()) {
                        return true;
                    }
                }
            }
            // ScopedClassHierarchy falls back to the root if none of the
            // declared supertypes resolve. Object has no superclass.
            if !resolved
                && self.db.fqn(base) != "java.lang.Object"
                && platform::member_views(&Ty::named("Object"), release)
                    .any(|view| visible(view, false))
            {
                return true;
            }
        }
        false
    }
}
