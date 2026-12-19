//! MethodSignatureUtil compares parameters after substituting the enclosing
//! types and unifying the method's own type variables. Overload applicability
//! (widening, boxing and wildcard capture) is a different relation.
use super::{Bindings, Resolver, Ty, functional::platform, types::Identity};
use crate::SymbolId;
use rivo_java_se::generics;
use std::borrow::Cow;

pub(super) struct Signature {
    inputs: Vec<Ty>,
    // Declaration order determines erasure. Equality compares the sets
    // of upper bounds independently for each method variable.
    bounds: Vec<Vec<Ty>>,
}

fn with_variables<'a, 'n>(
    args: &'a Bindings,
    names: impl Iterator<Item = &'n str>,
) -> Cow<'a, Bindings> {
    let mut bindings = Cow::Borrowed(args);
    for (i, name) in names.enumerate() {
        bindings.to_mut().insert(
            name.to_owned(),
            Ty {
                identity: Identity::MethodParameter(i as u32),
                ..Ty::default()
            },
        );
    }
    bindings
}

fn equivalent_bounds(left: &[Ty], right: &[Ty]) -> bool {
    let included = |a: &[Ty], b: &[Ty]| {
        a.iter()
            .all(|ty| !ty.unknown() && ((ty.name == "Object" && ty.dims == 0) || b.contains(ty)))
    };
    included(left, right) && included(right, left)
}

impl Signature {
    fn new(mut inputs: Vec<Ty>, bounds: Vec<Vec<Ty>>, raw: bool) -> Self {
        if !raw {
            return Self { inputs, bounds };
        }
        // HierarchicalMethodSignature takes the original parameter types
        // even for a raw super. Only substitutions involving a raw variable
        // disappear inside a parameterized type. Fixed arguments survive.
        fn project(t: &mut Ty, bounds: &[Vec<Ty>], outer: bool) {
            if let Identity::MethodParameter(_) = t.identity {
                let bound = leftmost(t, bounds);
                let dims = t.dims + bound.map_or(0, |b| b.dims);
                t.name = bound.map_or("Object", |b| b.name.as_str()).to_owned();
                t.dims = dims;
                t.identity = Identity::Raw;
            }
            if t.identity == Identity::Raw && outer {
                t.identity = Identity::Named;
            }
            if let Some(enclosing) = &mut t.enclosing {
                project(enclosing, bounds, false);
            }
            for arg in &mut t.args {
                project(arg, bounds, false);
            }
            if !t.args.is_empty() && t.args.iter().all(|a| a.identity == Identity::Raw) {
                t.args.clear();
            }
        }
        for input in &mut inputs {
            project(input, &bounds, true);
        }
        Self {
            inputs,
            bounds: Vec::new(),
        }
    }

    pub(super) fn from_platform(
        sig: &generics::Signature,
        args: &Bindings,
        raw: bool,
    ) -> Option<Self> {
        let bindings = with_variables(args, sig.parameters.iter().map(|p| p.name.as_str()));
        let convert = |t: &generics::Type| platform::signature_type(t, &bindings);
        let bounds = sig
            .parameters
            .iter()
            .map(|p| p.bounds.iter().map(convert).collect::<Option<Vec<_>>>())
            .collect::<Option<_>>()?;
        let inputs = sig.inputs.iter().map(convert).collect::<Option<_>>()?;
        Some(Self::new(inputs, bounds, raw))
    }

    pub(super) fn same_as(&self, parent: &Self) -> bool {
        self.inputs == parent.inputs
            && self.bounds.len() == parent.bounds.len()
            && self
                .bounds
                .iter()
                .zip(&parent.bounds)
                .all(|(a, b)| equivalent_bounds(a, b))
    }

    /// JLS 8.4.2 is asymmetric. A non-generic method may also implement
    /// the erasure of a generic declaration, never the other way around.
    pub(super) fn sub_of(&self, parent: &Self, r: &Resolver<'_>) -> bool {
        if self.inputs.len() != parent.inputs.len()
            || self.inputs.iter().chain(&parent.inputs).any(Ty::unknown)
        {
            return false;
        }
        if self.same_as(parent) {
            return true;
        }
        self.bounds.is_empty()
            && self.inputs.iter().zip(&parent.inputs).all(|(sub, sup)| {
                if !sub.args.is_empty() || sub.enclosing.is_some() {
                    return false;
                }
                let mut dims = sup.dims;
                let Some(bound) = leftmost(sup, &parent.bounds) else {
                    return sub.name == "Object"
                        && sub.identity == Identity::Named
                        && sub.dims == dims;
                };
                if matches!(sup.identity, Identity::MethodParameter(_)) {
                    dims += bound.dims;
                }
                if sub.dims != dims {
                    return false;
                }
                // A class variable can be projected into the overriding
                // declaration's context. Erase from the variable's own
                // declaration, not a possibly shadowing name at the use.
                if let Identity::Variable(declaration) = bound.identity {
                    return sub.identity == Identity::Named
                        && r.erased_variable(declaration, &bound.name).as_ref() == Some(&sub.name);
                }
                sub.identity == bound.identity && bound.name == sub.name
            })
    }
}

fn leftmost<'a>(mut ty: &'a Ty, bounds: &'a [Vec<Ty>]) -> Option<&'a Ty> {
    for _ in 0..=bounds.len() {
        let Identity::MethodParameter(i) = ty.identity else {
            return Some(ty);
        };
        ty = bounds.get(i as usize)?.first()?;
    }
    None
}

impl Resolver<'_> {
    pub(super) fn signature_bindings(&self, class: SymbolId, ty: &Ty) -> Bindings {
        let mut args = self.class_params(class, ty);
        if self.is_raw(class, ty) {
            for name in &self.db.symbol(class).type_params {
                if let Some(binding) = args.get_mut(name) {
                    binding.identity = Identity::Raw;
                }
            }
        }
        args
    }

    pub(super) fn signature(&self, id: SymbolId, args: &Bindings) -> Signature {
        let unit = self.db.unit(id.file);
        let method = self.db.symbol(id);
        let bindings = with_variables(args, method.type_params.iter().map(String::as_str));
        let convert = |t: &str| self.signature_type(id, t, &bindings);
        let inputs = method.params.iter().map(|p| convert(&p.ty)).collect();
        let bounds = method
            .type_params
            .iter()
            .map(|var| unit.upper_bounds(method, var).map(convert).collect())
            .collect();
        Signature::new(
            inputs,
            bounds,
            args.values().any(|v| v.identity == Identity::Raw),
        )
    }

    pub(super) fn matching_parameters(
        &self,
        implementation: SymbolId,
        actual_params: &Bindings,
        declaration: SymbolId,
        base_params: &Bindings,
    ) -> bool {
        self.db.symbol(implementation).params.len() == self.db.symbol(declaration).params.len()
            && self
                .signature(implementation, actual_params)
                .sub_of(&self.signature(declaration, base_params), self)
    }
}

/// Raw class variables are substituted by their erased leftmost bounds.
/// Preserve their origin for erasure of the enclosing signature.
pub(super) fn raw_bindings(parameters: &[generics::Parameter]) -> Bindings {
    let mut args = Bindings::new();
    for variable in parameters {
        let mut erased = variable
            .bounds
            .first()
            .and_then(|bound| platform::expand(bound, &args))
            .filter(|ty| !ty.unknown())
            .unwrap_or_else(|| Ty::named("Object"));
        erased.identity = Identity::Raw;
        erased.args.clear();
        args.insert(variable.name.clone(), erased);
    }
    args
}

impl platform::View {
    pub(super) fn overridden<'a>(
        &'a self,
        resolver: &'a Resolver<'_>,
        id: SymbolId,
        actual: &'a Signature,
    ) -> impl Iterator<Item = &'a generics::Method> {
        let child = resolver.db.symbol(id);
        let is_static = child.has_flag("static");
        let raw = self.args.is_empty() && !self.decl.parameters.is_empty();
        let args = if raw {
            Cow::Owned(raw_bindings(&self.decl.parameters))
        } else {
            Cow::Borrowed(&self.args)
        };
        self.decl.super_methods(&child.name).filter(move |m| {
            m.is_static == is_static
                && !(is_static && self.decl.interface)
                && m.signature().is_some_and(|sig| {
                    sig.inputs.len() == actual.inputs.len()
                        && Signature::from_platform(sig, &args, raw)
                            .is_some_and(|base| actual.sub_of(&base, resolver))
                })
        })
    }
}
