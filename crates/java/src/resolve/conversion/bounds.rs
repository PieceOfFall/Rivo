//! Assignability after substitution of a method type parameter (JLS 4.5.1,
//! 18.4). A raw conversion cost alone cannot validate a parameterized bound.
use super::{Identity, Resolver, Ty};
use rivo_java_se::generics::Variance;

impl Resolver<'_> {
    pub(in crate::resolve) fn satisfies_bound(
        &self,
        actual: &Ty,
        bound: &Ty,
        release: Option<u16>,
    ) -> Option<bool> {
        self.bound_conversion(actual, bound, release, 0, &mut 1024)
    }

    fn bound_conversion(
        &self,
        actual: &Ty,
        bound: &Ty,
        release: Option<u16>,
        depth: u8,
        remaining: &mut usize,
    ) -> Option<bool> {
        if depth >= 24 || actual.unknown() || bound.unknown() {
            return None;
        }
        *remaining = remaining.checked_sub(1)?;
        if actual == bound {
            return Some(true);
        }
        // Expand a caller's variable at the point where a supertype is
        // needed. Inside Comparable<T>, T still denotes that same variable.
        if matches!(actual.identity, Identity::Variable(_) | Identity::Capture) && actual.dims == 0
        {
            let upper = self.read_receiver(actual.clone());
            return self.bound_conversion(&upper, bound, release, depth + 1, remaining);
        }
        if actual.identity == Identity::Intersection {
            let mut result = Some(false);
            for ty in &actual.args {
                match self.bound_conversion(ty, bound, release, depth + 1, remaining) {
                    Some(true) => return Some(true),
                    None => result = None,
                    Some(false) => {}
                }
            }
            return result;
        }
        if self.conversion_at(actual, bound, release).is_none() {
            // A declaration can be known from the caller's Java release even
            // when it has no navigable source unit. Only an incomplete pair
            // requires deferring the decision to a larger binding scope.
            let resolved = |ty: &Ty| {
                self.class(ty).is_some()
                    || rivo_java_se::reference_assignable(&ty.name, "Object", release) == Some(true)
            };
            return (actual.dims > 0
                || bound.dims > 0
                || ((resolved(actual) || resolved(bound))
                    && !self.undecided_platform(actual, bound, release)))
            .then_some(false);
        }
        if bound.args.is_empty() || actual.name == "<null>" {
            return Some(true);
        }
        let view = self.projected_super(actual, &bound.name, release)?;
        if view.args.is_empty() {
            // Method invocation permits an unchecked conversion from a raw type.
            return Some(true);
        }
        if view.args.len() != bound.args.len() {
            return None;
        }
        for (required, supplied) in bound.args.iter().zip(&view.args) {
            *remaining = remaining.checked_sub(1)?;
            if required == supplied || required.variance == Variance::Any {
                continue;
            }
            if required.variance == Variance::Extends
                && required.name == "Object"
                && required.dims == 0
            {
                continue;
            }
            if required.variance == Variance::Exact
                || !(supplied.variance == Variance::Exact || supplied.variance == required.variance)
            {
                return Some(false);
            }
            let mut left = required.clone();
            let mut right = supplied.clone();
            left.variance = Variance::Exact;
            right.variance = Variance::Exact;
            // ? extends U accepts S <: U. ? super L accepts L <: S.
            let (from, to) = if required.variance == Variance::Super {
                (&left, &right)
            } else {
                (&right, &left)
            };
            if !self.bound_conversion(from, to, release, depth + 1, remaining)? {
                return Some(false);
            }
        }
        Some(true)
    }
}
