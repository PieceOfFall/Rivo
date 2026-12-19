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
        self.matching_signatures(name, actual, raw, false)
    }

    fn matching_signatures<'a>(
        &'a mut self,
        name: &'a str,
        actual: &'a [Ty],
        raw: bool,
        is_static: bool,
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
        let interface = self.decl.interface;
        self.decl.super_methods(name).filter(move |m| {
            m.is_static == is_static
                && !(is_static && interface)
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
    /// Resolve direct parent declarations in the extending type's own
    /// lexical scope. The name remains available at a binary boundary where
    /// the declaration has not yet been added to the inspection snapshot.
    pub fn direct_super_types(&self, owner: SymbolId) -> Vec<(String, Option<SymbolId>)> {
        self.immediate_parents(owner, &self.declaration_type(owner))
            .into_iter()
            .map(|parent| {
                let class = self.class(&parent);
                (parent.name, class)
            })
            .collect()
    }

    /// Check the full source/ABI ancestry, including transitive unresolved
    /// parents. An incomplete hierarchy cannot prove the absence of a member.
    pub fn hierarchy_resolved(&self, owner: SymbolId) -> bool {
        let hierarchy = self.lineage(&self.declaration_type(owner));
        !hierarchy.is_empty()
            && hierarchy.iter().all(|(base, ty, _)| {
                self.immediate_parents(*base, ty).into_iter().all(|parent| {
                    if let Some(resolved) = self.class(&parent) {
                        return hierarchy.iter().any(|(id, _, _)| *id == resolved);
                    }
                    self.platform_parent(&parent.name, base.file)
                })
            })
    }

    /// Platform declarations come from the selected release catalog rather
    /// than from the project or transient archive overlay.
    pub fn platform_parent(&self, name: &str, file: u32) -> bool {
        let release = self.db.release(file);
        if name.contains('.') {
            generics::class_for_inheritance(name, release).is_some()
        } else {
            generics::class_for_inheritance(&format!("java.lang.{name}"), release).is_some()
        }
    }

    /// A PSI hierarchical signature includes inherited static methods from
    /// classes. Interfaces do not pass their static methods to implementors.
    pub fn has_super_signature(&self, id: SymbolId, visible: impl Fn(u32) -> bool) -> bool {
        self.matching_super(
            id,
            |base| visible(base.file),
            |_| true,
            Some(&|_| true),
            &visible,
        )
    }

    pub(crate) fn has_navigation_super(
        &self,
        id: SymbolId,
        in_scope: impl Fn(SymbolId) -> bool,
        matches: impl Fn(&str) -> bool,
    ) -> bool {
        let method = self.db.symbol(id);
        !method.has_flag("static")
            && self.matching_super(id, in_scope, matches, self.catalog, &|_| true)
    }

    fn matching_super(
        &self,
        id: SymbolId,
        in_scope: impl Fn(SymbolId) -> bool,
        matches: impl Fn(&str) -> bool,
        known: Option<&(dyn Fn(&str) -> bool + Sync)>,
        visible_file: &dyn Fn(u32) -> bool,
    ) -> bool {
        let method = self.db.symbol(id);
        if method.kind != Kind::Method || method.has_flag("private") {
            return false;
        }
        if self.has_matching_super_base(id, |base| in_scope(base) && matches(&self.db.fqn(base))) {
            return true;
        }
        let (Some(known), Some(owner)) = (known, self.db.owner_type(id)) else {
            return false;
        };
        if self.db.unit(id.file).lang != Lang::Java {
            return false;
        }
        let release = self.db.release(id.file);
        let actual = std::cell::OnceCell::new();
        let visible = |mut view: platform::View, raw| {
            if !known(&view.name) || view.decl.super_methods(&method.name).next().is_none() {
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
                && view
                    .matching_signatures(&method.name, params, raw, method.has_flag("static"))
                    .next()
                    .is_some()
        };
        // PsiClassImplUtil.getSuperTypes inserts Object when there is no
        // extends list, including for an interface. Follow the owner chain
        // through project declarations and the platform with the same rule.
        for (base, ty, _) in self.lineage(&self.declaration_type(owner)) {
            if !visible_file(base.file) {
                continue;
            }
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

impl Resolver<'_> {
    /// FindSuperElementsHelper also considers an existing public implementation
    /// inherited into a subclass which introduces a new interface.
    pub fn has_sibling_super(
        &self,
        method: SymbolId,
        budget: &rivo_core::Budget,
    ) -> anyhow::Result<bool> {
        use crate::index::SourceRefKind;
        use std::collections::HashSet;
        let db = self.db;
        let s = db.symbol(method);
        if s.kind != Kind::Method
            || !s.has_flag("public")
            || s.has_flag("static")
            || s.has_flag("abstract")
            || s.has_flag("native")
        {
            return Ok(false);
        }
        let Some(root) = db.owner_type(method) else {
            return Ok(false);
        };
        let class = db.symbol(root);
        if class.kind != Kind::Class
            || class.has_flag("final")
            || class.is_anonymous()
            || db.fqn(root) == "java.lang.Object"
        {
            return Ok(false);
        }
        let mut todo = vec![root];
        let mut seen = HashSet::from([root]);
        while let Some(parent) = todo.pop() {
            for (index, site) in db
                .source_refs_named(&db.symbol(parent).name)
                .iter()
                .enumerate()
            {
                if index.is_multiple_of(64) {
                    budget.check()?;
                }
                let SourceRefKind::SuperType(local) = site.kind else {
                    continue;
                };
                let child = SymbolId {
                    file: site.file,
                    local,
                };
                if seen.contains(&child) {
                    continue;
                }
                let ty = self.declaration_type(child);
                let direct = self.immediate_parents(child, &ty);
                if !direct.iter().any(|p| self.class(p) == Some(parent)) {
                    continue;
                }
                seen.insert(child);
                todo.push(child);
                if direct.len() < 2 {
                    continue;
                }
                let Some((_, base, _)) =
                    self.lineage(&ty).into_iter().find(|(id, _, _)| *id == root)
                else {
                    continue;
                };
                let actual = self.class_params(root, &base);
                for iface in direct {
                    if let Some(decl) = self.class(&iface) {
                        if db.symbol(decl).kind != Kind::Interface {
                            continue;
                        }
                        for (owner, bound, _) in self.lineage(&iface) {
                            let named = db.named(&s.name);
                            let start = named.partition_point(|id| id.file < owner.file);
                            for &id in named[start..].iter().take_while(|id| id.file == owner.file)
                            {
                                let candidate = db.symbol(id);
                                if candidate.owner == Some(owner.local)
                                    && candidate.kind == Kind::Method
                                    && !candidate.has_flag("static")
                                    && !candidate.has_flag("private")
                                    && self.matching_parameters(
                                        method,
                                        &actual,
                                        id,
                                        &self.class_params(owner, &bound),
                                    )
                                {
                                    return Ok(true);
                                }
                            }
                        }
                    } else if self.platform_type(&iface) {
                        let args = s
                            .params
                            .iter()
                            .map(|p| self.ty(method.file, s.owner, &p.ty, &actual))
                            .collect::<Vec<_>>();
                        for mut view in platform::views(&iface, db.release(child.file)) {
                            if view.decl.interface
                                && view
                                    .overridden(&s.name, &args, iface.args.is_empty())
                                    .next()
                                    .is_some()
                            {
                                return Ok(true);
                            }
                        }
                    }
                }
            }
        }
        Ok(false)
    }
}
