//! Upper bounds of standalone invocations and capture of a parameterized
//! receiver (JLS 18.4, 5.1.10). The same upper bound can be used for reading
//! a member, but only a lower bound permits writing a non-null argument.
use super::{Bindings, Identity, Resolver, SymbolId, Ty, Variance};

impl Ty {
    pub(in crate::resolve) fn size(&self) -> usize {
        1 + self.args.iter().map(Ty::size).sum::<usize>()
            + self.enclosing.as_deref().map_or(0, Ty::size)
    }

    pub(super) fn lineage_roots(&self, level: &mut Vec<(Ty, u32)>) {
        if self.dims != 0 {
            return;
        }
        match self.identity {
            Identity::Capture => self.args[0].lineage_roots(level),
            Identity::Intersection => {
                for bound in &self.args {
                    bound.lineage_roots(level);
                }
            }
            _ => level.push((self.clone(), 0)),
        }
    }

    pub(in crate::resolve) fn read_bound(&self) -> &Self {
        if self.identity == Identity::Capture && self.dims == 0 {
            self.args[0].read_bound()
        } else {
            self
        }
    }

    fn depends_on_variable(&self) -> bool {
        matches!(self.identity, Identity::MethodParameter(_))
            || self.args.iter().any(Ty::depends_on_variable)
            || self
                .enclosing
                .as_deref()
                .is_some_and(Ty::depends_on_variable)
    }
}

impl Resolver<'_> {
    /// Follow dependent upper bounds only when a value is used as a
    /// receiver. In T extends Comparable<T> the inner T remains the
    /// original variable. Limit cycles in incomplete source programs.
    pub(in crate::resolve) fn read_receiver(&self, mut ty: Ty) -> Ty {
        if ty.dims > 0 {
            return ty;
        }
        let mut limit = 1024usize;
        for _ in 0..32 {
            if ty.identity == Identity::Capture {
                ty = ty.read_bound().clone();
            }
            if matches!(ty.variance, Variance::Super | Variance::Any) {
                return Ty::named("Object");
            }
            let Identity::Variable(id) = ty.identity else {
                return ty;
            };
            ty = self.upper_bound(id, &ty.name, &Bindings::new(), None);
            let Some(remaining) = limit.checked_sub(ty.size()) else {
                break;
            };
            limit = remaining;
        }
        Ty::default()
    }

    fn upper_bound(&self, id: SymbolId, name: &str, map: &Bindings, extension: Option<Ty>) -> Ty {
        let unit = self.db.unit(id.file);
        let symbol = self.db.symbol(id);
        let mut bounds = Vec::new();
        for ty in extension.into_iter().chain(
            unit.upper_bounds(symbol, name)
                .map(|text| self.ty(id.file, Some(id.local), text, map)),
        ) {
            if ty.unknown() {
                return Ty::default();
            }
            if ty.identity == Identity::Intersection {
                bounds.extend(ty.args);
            } else if ty != Ty::named("Object") {
                bounds.push(ty);
            }
            if bounds.len() > 64 {
                return Ty::default();
            }
        }
        self.intersection(bounds, self.db.release(id.file))
    }

    pub(super) fn intersection(&self, mut bounds: Vec<Ty>, release: Option<u16>) -> Ty {
        if bounds.len() > 1 {
            // PsiIntersectionType.flatten removes a conjunct when a
            // stronger one is assignable to it. Keep the declaration's
            // parameterization when doing that comparison (JLS 5.1.10).
            let mut reduced = Vec::new();
            for ty in bounds {
                let subtype = |sub: &Ty, base: &Ty| {
                    if sub == base {
                        return true;
                    }
                    if sub.dims != 0
                        || base.dims != 0
                        || !matches!(sub.identity, Identity::Named | Identity::Declared(_))
                        || !matches!(base.identity, Identity::Named | Identity::Declared(_))
                    {
                        return false;
                    }
                    if base.args.is_empty() && base.enclosing.is_none() {
                        return self.conversion_at(sub, base, release).is_some();
                    }
                    self.projected_super(sub, &base.name, release).as_ref() == Some(base)
                };
                if !reduced.iter().any(|other| subtype(other, &ty)) {
                    reduced.retain(|other| !subtype(&ty, other));
                    reduced.push(ty);
                }
            }
            bounds = reduced;
        }
        match bounds.len() {
            0 => Ty::named("Object"),
            1 => bounds.pop().unwrap(),
            _ => Ty {
                identity: Identity::Intersection,
                args: bounds,
                ..Ty::default()
            },
        }
    }

    /// Take all substitutions from the original qualifier simultaneously.
    /// In B extends Stage<T,B> the inner B stays behind a wildcard until
    /// the next member selection. Eager expansion would never terminate.
    pub(in crate::resolve) fn member_params(&self, id: SymbolId, ty: &Ty) -> Bindings {
        let base = self.class_params(id, ty);
        if !ty.args.iter().any(|arg| arg.variance != Variance::Exact) {
            return base;
        }
        let mut captured = base.clone();
        for (name, arg) in self.db.symbol(id).type_params.iter().zip(&ty.args) {
            if arg.variance == Variance::Exact {
                continue;
            }
            let mut bound = arg.clone();
            bound.variance = Variance::Exact;
            let extension = (arg.variance == Variance::Extends).then(|| bound.clone());
            let mut args = vec![self.upper_bound(id, name, &base, extension)];
            if arg.variance == Variance::Super {
                args.push(bound);
            }
            captured.insert(
                name.clone(),
                Ty {
                    identity: Identity::Capture,
                    args,
                    ..Ty::default()
                },
            );
        }
        captured
    }

    /// Resolve dependencies before using an upper bound. A method variable
    /// shadows an enclosing type variable or imported class of the same name.
    pub(in crate::resolve) fn complete_bounds(&self, id: SymbolId, map: &mut Bindings) {
        let symbol = self.db.symbol(id);
        let vars = &symbol.type_params;
        if vars.len() > 64 {
            return;
        }
        let mut pending: Vec<_> = vars.iter().filter(|v| !map.contains_key(*v)).collect();
        for (i, name) in pending.iter().enumerate() {
            map.insert(
                (*name).clone(),
                Ty {
                    identity: Identity::MethodParameter(i as u32),
                    ..Ty::default()
                },
            );
        }
        let mut left = 1024usize;
        while !pending.is_empty() {
            let count = pending.len();
            pending.retain(|name| {
                let bound = self.upper_bound(id, name, map, None);
                let Some(rest) = left.checked_sub(bound.size()) else {
                    return true;
                };
                if bound.unknown() || bound.depends_on_variable() {
                    return true;
                }
                left = rest;
                map.insert((*name).clone(), bound);
                false
            });
            // Cyclic constraints need a fresh inference variable. Preserve
            // the partial solution instead of inventing an instantiation.
            if pending.len() == count {
                break;
            }
        }
        for name in pending {
            map.remove(name);
        }
    }
}

impl Resolver<'_> {
    /// Follow the substituted source hierarchy up to every SDK boundary.
    /// A project class can implement an SDK interface without that interface
    /// being loaded as a project declaration.
    pub(in crate::resolve) fn projected_super(
        &self,
        sub: &Ty,
        name: &str,
        release: Option<u16>,
    ) -> Option<Ty> {
        if sub.name == name {
            return Some(sub.clone());
        }
        let platform = |base: &Ty| {
            if base.name == name {
                return Some(base.clone());
            }
            if !rivo_java_se::is_platform_type(&base.name) {
                return None;
            }
            let view = crate::resolve::functional::platform::signature_views(base, release, false)
                .find(|v| super::implicit_java_name(&v.name) == name)?;
            let args = view
                .decl
                .parameters
                .iter()
                .map(|p| view.args.get(&p.name).cloned())
                .collect::<Option<_>>()?;
            Some(Ty {
                args,
                ..Ty::named(name)
            })
        };
        if self.class(sub).is_none() {
            return platform(sub);
        }
        for (owner, ty, _) in self.signature_lineage(sub) {
            if ty.name == name {
                return Some(ty);
            }
            for parent in self.signature_parents(owner, &ty) {
                if self.class(&parent).is_none()
                    && let Some(found) = platform(&parent)
                {
                    return Some(found);
                }
            }
        }
        None
    }
}

impl Resolver<'_> {
    /// Reduce S <: C<T> using S's actual parameterization of C. In
    /// particular an implementation's type variables need not be in the
    /// order declared by its API, or even have the same arity.
    pub(in crate::resolve) fn inference_input<'a>(
        &self,
        formal: &Ty,
        actual: &'a Ty,
        release: Option<u16>,
    ) -> Option<std::borrow::Cow<'a, Ty>> {
        use std::borrow::Cow;
        if formal.args.is_empty()
            || actual.dims != formal.dims
            || actual.unknown()
            || actual.primitive()
            || actual.name.starts_with('<')
        {
            return None;
        }
        let mut value = Cow::Borrowed(actual.read_bound());
        if value.args.iter().any(|arg| arg.variance != Variance::Exact) {
            let captured = self.class(&value).map(|owner| {
                let map = self.member_params(owner, &value);
                (owner, map)
            });
            for (i, arg) in value.to_mut().args.iter_mut().enumerate() {
                if arg.variance == Variance::Exact {
                    continue;
                }
                if let Some((owner, params)) = &captured
                    && let Some(name) = self.db.symbol(*owner).type_params.get(i)
                    && let Some(bound) = params.get(name)
                {
                    *arg = bound.clone();
                } else {
                    let variance = arg.variance;
                    arg.variance = Variance::Exact;
                    let mut bounds = vec![if variance == Variance::Extends {
                        arg.clone()
                    } else {
                        Ty::named("Object")
                    }];
                    if variance == Variance::Super {
                        bounds.push(arg.clone());
                    }
                    *arg = Ty {
                        identity: Identity::Capture,
                        args: bounds,
                        ..Ty::default()
                    };
                }
            }
        }
        if value.name == formal.name {
            return Some(value);
        }
        if value.dims > 0 {
            value.to_mut().dims = 0;
        }
        self.projected_super(&value, &formal.name, release)
            .map(Cow::Owned)
    }
}
