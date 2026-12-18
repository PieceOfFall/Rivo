//! Type-variable inference and invocation applicability within a source overload set.
use super::{Bindings, Resolver, SymbolId, Ty};
use rivo_syntax::{Expr, Lang, Symbol};

type SourceArguments<'a> = Option<(u32, &'a [Expr])>;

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
}

impl Resolver<'_> {
    pub(super) fn applicable(
        &self,
        id: SymbolId,
        args: &[Ty],
        class_params: &Bindings,
        release: Option<u16>,
        source: SourceArguments<'_>,
    ) -> Option<Applicable> {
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
    ) -> Option<Applicable> {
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
        let mut uncertain = false;
        for (i, actual) in args.iter().enumerate() {
            let formal = params.get(i).or_else(|| params.last())?;
            let text = if expand {
                formal.ty.trim_end_matches("...")
            } else {
                formal.ty.as_str()
            };
            let mut target = self.ty(id.file, s.owner, text, &map);
            if !s.type_params.is_empty() {
                infer(s, &target, actual, &mut map);
                target = self.ty(id.file, s.owner, text, &map);
            }
            if actual.name == "<lambda>"
                && let Some((file, expressions)) = source
                && self.db.unit(file).lang == Lang::Java
                && let Some(Expr::Functional(offset)) = expressions.get(i)
                && !self.possible_functional_target(file, *offset, &target, release)
            {
                return None;
            }
            if !actual.unknown() && actual.primitive() != target.primitive() {
                phase = phase.max(Phase::Loose);
            }
            match self.conversion_at(actual, &target, release) {
                Some(cost) => score += cost,
                None if self.undecided_platform(actual, &target, release) => uncertain = true,
                None => return None,
            }
        }
        // Erasure uses the leftmost bound only. Invocation applicability
        // requires all bounds after substituting every inferred variable.
        let unit = self.db.unit(id.file);
        for var in &s.type_params {
            let Some(actual) = map.get(var) else { continue };
            for text in unit.upper_bounds(s, var) {
                let bound = self.ty(id.file, s.owner, text, &map);
                if self.conversion_at(actual, &bound, release).is_some() {
                    continue;
                }
                if actual.dims > 0
                    || bound.dims > 0
                    || rivo_java_se::reference_assignable(&actual.name, &bound.name, release)
                        == Some(false)
                    || (self.class(actual).is_some() && self.class(&bound).is_some())
                {
                    return None;
                }
                uncertain = true;
            }
        }
        let mut result = self.ty(id.file, s.owner, &s.ty, &map);
        if s.type_params.contains(&result.name) && !map.contains_key(&result.name) {
            result = Ty::default();
        }
        Some(Applicable {
            phase,
            score,
            result,
            uncertain,
        })
    }
}
pub(super) fn infer(method: &Symbol, formal: &Ty, actual: &Ty, map: &mut Bindings) {
    if method.type_params.contains(&formal.name) && !actual.unknown() {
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
    } else if formal.name == actual.name {
        for (f, a) in formal.args.iter().zip(&actual.args) {
            infer(method, f, a, map);
        }
    }
}
