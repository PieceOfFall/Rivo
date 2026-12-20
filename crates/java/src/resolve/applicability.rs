//! Type-variable inference and invocation applicability within a source overload set.
use super::{Bindings, Resolver, SymbolId, Ty};
use rivo_syntax::{Expr, Lang, Reference, ResultContext, Symbol};

#[derive(Clone, Copy)]
pub(super) struct SourceArguments<'a> {
    pub file: u32,
    pub expressions: &'a [Expr],
    pub site: Option<&'a Reference>,
}

impl<'a> SourceArguments<'a> {
    pub fn invocation(file: u32, r: &'a Reference) -> Self {
        Self {
            file,
            expressions: &r.args,
            site: Some(r),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Phase {
    Strict,
    Loose,
    Variable,
}

pub(super) struct Applicable {
    pub phase: Phase,
    pub score: u32,
    pub result: Ty,
    pub uncertain: bool,
    pub missing_class: bool,
}

impl Resolver<'_> {
    pub(super) fn accepts_functional_argument(
        &self,
        source: SourceArguments<'_>,
        i: usize,
        target: &Ty,
        release: Option<u16>,
    ) -> bool {
        if self.db.unit(source.file).lang == Lang::Java
            && let Some(Expr::Functional(offset)) = source.expressions.get(i)
        {
            return self.possible_functional_target(source.file, *offset, target, release);
        }
        true
    }

    /// Method arguments are resolved in the caller, prior to substituting
    /// the signature in the declaration's own scope.
    pub(super) fn bind_explicit<'a>(
        &self,
        file: u32,
        r: &Reference,
        names: impl ExactSizeIterator<Item = &'a str>,
        map: &mut Bindings,
    ) -> Option<bool> {
        let types = self.db.unit(file).method_type_arguments(r.at.start);
        if types.is_empty() || names.len() == 0 {
            return Some(false);
        }
        if names.len() != types.len() {
            return None;
        }
        for (name, text) in names.zip(types) {
            let ty = self.checked_ty_at(file, r.owner(), text, r.at.start).ok()?;
            if ty.unknown()
                || ty.primitive()
                || ty.variance != rivo_java_se::generics::Variance::Exact
            {
                return None;
            }
            map.insert(name.to_owned(), ty);
        }
        Some(true)
    }

    pub(super) fn applicable(
        &self,
        id: SymbolId,
        args: &[Ty],
        class_params: &Bindings,
        release: Option<u16>,
        source: SourceArguments<'_>,
    ) -> Option<Applicable> {
        self.applicable_with_bindings(id, args, class_params, release, source)
            .map(|(call, _)| call)
    }

    pub(super) fn applicable_with_bindings(
        &self,
        id: SymbolId,
        args: &[Ty],
        class_params: &Bindings,
        release: Option<u16>,
        source: SourceArguments<'_>,
    ) -> Option<(Applicable, Bindings)> {
        let params = &self.db.symbol(id).params;
        // A varargs declaration participates as a fixed array first.
        if args.len() == params.len()
            && let Some(call) = self.try_invocation(id, args, class_params, release, source, false)
        {
            return Some(call);
        }
        if args.len() + 1 >= params.len() && params.last().is_some_and(|p| p.ty.ends_with("...")) {
            return self.try_invocation(id, args, class_params, release, source, true);
        }
        None
    }

    fn try_invocation(
        &self,
        id: SymbolId,
        args: &[Ty],
        class_params: &Bindings,
        release: Option<u16>,
        source: SourceArguments<'_>,
        expand: bool,
    ) -> Option<(Applicable, Bindings)> {
        let s = self.db.symbol(id);
        let params = &s.params;
        let mut phase = if expand {
            Phase::Variable
        } else {
            Phase::Strict
        };
        let mut score = 0;
        let mut map = class_params.clone();
        map.retain(|name, _| !s.type_params.contains(name));
        let explicit = if let Some(r) = source.site
            && !s.type_params.is_empty()
        {
            self.bind_explicit(
                source.file,
                r,
                s.type_params.iter().map(String::as_str),
                &mut map,
            )?
        } else {
            false
        };
        let mut uncertain = false;
        let mut missing_class = false;
        for (i, actual) in args.iter().enumerate() {
            let formal = params.get(i).or_else(|| params.last())?;
            let text = if expand {
                formal.ty.trim_end_matches("...")
            } else {
                formal.ty.as_str()
            };
            let mut target = self.ty(id.file, Some(id.local), text, &map);
            if !explicit && !s.type_params.is_empty() {
                self.infer_input(s, &target, actual, &mut map, release);
                target = self.ty(id.file, Some(id.local), text, &map);
            }
            if actual.name == "<lambda>"
                && !self.accepts_functional_argument(source, i, &target, release)
            {
                return None;
            }
            if !actual.unknown() && actual.primitive() != target.primitive() {
                phase = phase.max(Phase::Loose);
            }
            match self.conversion_at(actual, &target, release) {
                Some(cost) => score += cost,
                // ExpressionCompatibilityConstraint accepts a class type
                // whose declaration cannot be resolved during inference.
                None if !explicit
                    && !s.type_params.is_empty()
                    && source.site.is_some()
                    && self.db.unit(source.file).lang == Lang::Java
                    && matches!(source.expressions.get(i), Some(Expr::Typed(_)))
                    && actual.dims == 0
                    && !actual.primitive()
                    && !actual.name.starts_with('<')
                    && matches!(actual.identity, super::types::Identity::Named)
                    && self.class(actual).is_none()
                    && !rivo_java_se::is_platform_type(&actual.name)
                    && self.catalog.is_none_or(|known| !known(&actual.name)) =>
                {
                    missing_class = true
                }
                None if self.undecided_platform(actual, &target, release) => uncertain = true,
                None => return None,
            }
        }
        // Erasure uses the leftmost bound only. Invocation applicability
        // requires all bounds after substituting every inferred variable.
        let unit = self.db.unit(id.file);
        if !explicit
            && !s.type_params.is_empty()
            && let Some(r) = source.site
            && matches!(
                self.db.unit(source.file).result_context(r),
                ResultContext::Standalone | ResultContext::Discarded
            )
        {
            self.complete_bounds(id, &mut map);
        }
        for var in &s.type_params {
            let Some(actual) = map.get(var) else { continue };
            for text in unit.upper_bounds(s, var) {
                let bound = self.ty(id.file, Some(id.local), text, &map);
                match self.satisfies_bound(actual, &bound, release) {
                    Some(true) => {}
                    Some(false) => return None,
                    None => uncertain = true,
                }
            }
        }
        let mut result = self.ty(id.file, Some(id.local), &s.ty, &map);
        if s.type_params.contains(&result.name) && !map.contains_key(&result.name) {
            result = Ty::default();
        }
        Some((
            Applicable {
                phase,
                score,
                result,
                uncertain,
                missing_class,
            },
            map,
        ))
    }
    pub(super) fn infer_input(
        &self,
        method: &Symbol,
        formal: &Ty,
        actual: &Ty,
        map: &mut Bindings,
        release: Option<u16>,
    ) {
        if method.type_params.contains(&formal.name) && !actual.unknown() && actual.name != "<null>"
        {
            // Match the parameter's explicit dimensions first. For T[] and
            // int[][], T is int[], itself a reference type. The substituted
            // parameter still goes through normal applicability checks.
            if let Some(dims) = actual.dims.checked_sub(formal.dims) {
                map.entry(formal.name.clone()).or_insert_with(|| {
                    let mut item = actual.clone();
                    item.dims = dims;
                    item.boxed()
                });
            }
        } else if let Some(actual) = self.inference_input(formal, actual, release) {
            for (f, a) in formal.args.iter().zip(&actual.args) {
                self.infer_input(method, f, a, map, release);
            }
        }
    }
}
