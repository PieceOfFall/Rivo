//! Java 8 method invocation phases (JLS 15.12.2). Among applicable
//! declarations a method must be at least as specific in every position.
//! A low cost on one argument cannot compensate for an unrelated parameter.
use super::{
    Bindings, Resolved, Resolver, Ty,
    applicability::{Applicable, Phase},
};
use crate::SymbolId;
use rivo_syntax::{Expr, Lang, Reference, UseKind};

pub(super) struct Candidate {
    pub id: SymbolId,
    pub level: u32,
    pub call: Applicable,
}
impl Candidate {
    fn resolved(self) -> Resolved {
        if self.call.missing_class {
            Resolved {
                recovered: Some(self.id),
                ty: self.call.result,
                ..Resolved::default()
            }
        } else {
            Resolved::bound(self.id, self.call.result)
        }
    }
}

impl Resolver<'_> {
    fn ambiguous(&self, choices: Vec<Candidate>, file: u32, kind: UseKind) -> Resolved {
        let ty = if kind == UseKind::Call && self.db.unit(file).lang == Lang::Java {
            self.call_result(file, choices.iter().map(|c| &c.call.result))
        } else {
            Ty::default()
        };
        Resolved {
            ty,
            ambiguous: choices.into_iter().map(|c| c.id).collect(),
            ..Resolved::default()
        }
    }

    pub(super) fn choose(
        &self,
        mut choices: Vec<Candidate>,
        file: u32,
        receiver: &Ty,
        args: &[Ty],
        kind: UseKind,
        site: Option<&Reference>,
    ) -> Resolved {
        if choices.len() == 1 {
            return choices.remove(0).resolved();
        }
        if choices.iter().any(|c| c.call.uncertain) {
            return self.ambiguous(choices, file, kind);
        }
        if self.db.unit(file).lang != Lang::Java
            || choices
                .iter()
                .any(|c| self.db.unit(c.id.file).lang != Lang::Java)
        {
            let key = |c: &Candidate| (c.call.phase, c.call.score, c.level);
            choices.sort_by_key(key);
            let first = key(&choices[0]);
            choices.retain(|c| key(c) == first);
            return if choices.len() == 1 {
                choices.remove(0).resolved()
            } else {
                self.ambiguous(choices, file, kind)
            };
        }
        let earliest = choices
            .iter()
            .map(|c| c.call.phase)
            .min()
            .unwrap_or(Phase::Strict);
        choices.retain(|c| c.call.phase == earliest);
        if choices.len() == 1 {
            return choices.remove(0).resolved();
        }
        let arity = args.len() + usize::from(earliest == Phase::Variable);
        // A missing target type for a method reference or a lambda is not
        // evidence for selecting a particular overload.
        let incomplete = kind == UseKind::MethodRef
            || args.iter().any(|ty| ty.unknown() || ty.name == "<lambda>");
        // InferenceSession accepts a non-poly reference with no type.
        // An unresolved nested call cannot supply the child session required
        // by ExpressionCompatibilityConstraint. Neither implies a safe edit.
        let inferred = incomplete
            && kind == UseKind::Call
            && site.is_some_and(|r| {
                self.db
                    .unit(file)
                    .method_type_arguments(r.at.start)
                    .is_empty()
                    && choices
                        .iter()
                        .all(|c| !self.db.symbol(c.id).type_params.is_empty())
                    && args.iter().zip(&r.args).all(|(ty, expr)| {
                        if !ty.unknown() {
                            return ty.name != "<lambda>";
                        }
                        let Expr::Ref(at) = expr else { return false };
                        self.db.reference_at(file, *at).is_some_and(|id| {
                            match self.db.reference(id).kind {
                                UseKind::Value | UseKind::New => true,
                                UseKind::Call => {
                                    self.memo.get(&id).is_some_and(|v| v.def.is_some())
                                }
                                _ => false,
                            }
                        })
                    })
            });
        if choices.len().saturating_mul(arity.max(1)) > 8192 {
            return self.ambiguous(choices, file, kind);
        }
        let lineage = self.lineage(receiver);
        let formals = choices
            .iter()
            .map(|c| {
                let owner = self.db.owner_type(c.id);
                let class_params = lineage
                    .iter()
                    .find(|(id, _, _)| Some(*id) == owner)
                    .map(|(id, ty, _)| self.class_params(*id, ty))
                    .unwrap_or_default();
                self.specific_parameters(c, arity, class_params)
            })
            .collect::<Vec<_>>();
        let better = |i: usize, j: usize| {
            let a = &formals[i];
            let b = &formals[j];
            if a == b {
                // A superclass implementation takes precedence over the
                // same signature from an interface, regardless of path length.
                let interface = |id| {
                    self.db.owner_type(id).is_some_and(|owner| {
                        self.db.symbol(owner).kind == rivo_syntax::Kind::Interface
                    })
                };
                let left = interface(choices[i].id);
                let right = interface(choices[j].id);
                if left != right {
                    return !left;
                }
                if left {
                    // A shorter path through another direct superinterface
                    // cannot bring back a declaration that is overridden
                    // on the longer path (JLS 9.4.1).
                    if self.overrides(choices[i].id, choices[j].id) {
                        return true;
                    }
                    if self.overrides(choices[j].id, choices[i].id) {
                        return false;
                    }
                }
                return choices[i].level < choices[j].level;
            }
            if (incomplete && !inferred) || a.len() != b.len() {
                return false;
            }
            let mut strict = false;
            for (x, y) in a.iter().zip(b) {
                if x.name == y.name && x.dims == y.dims {
                    continue;
                }
                if x.unknown()
                    || y.unknown()
                    || x.primitive() != y.primitive()
                    || self.conversion_at(x, y, self.db.release(file)).is_none()
                {
                    return false;
                }
                strict = true;
            }
            strict
        };
        // One forward pass keeps the only possible winner. A second
        // confirms dominance without a quadratic pairwise matrix.
        let mut best = 0;
        for next in 1..choices.len() {
            if better(next, best) {
                best = next;
            }
        }
        if (0..choices.len()).all(|other| other == best || better(best, other)) {
            if inferred || choices.iter().any(|c| c.call.missing_class) {
                let chosen = choices[best].id;
                let ty = choices[best].call.result.clone();
                let mut multi = self.ambiguous(choices, file, kind);
                multi.recovered = Some(chosen);
                multi.ty = ty;
                return multi;
            }
            return choices.swap_remove(best).resolved();
        }
        self.ambiguous(choices, file, kind)
    }

    fn specific_parameters(&self, c: &Candidate, arity: usize, mut bindings: Bindings) -> Vec<Ty> {
        let method = self.db.symbol(c.id);
        for name in &method.type_params {
            // Inference can specialize an unconstrained variable to the
            // exact argument. Specificity must still honor its declared bound.
            if let Some(bound) = self.erased_variable(c.id, name) {
                bindings.insert(name.clone(), Ty::named(bound));
            }
        }
        let mut types: Vec<Ty> = method
            .params
            .iter()
            .map(|p| {
                let name = if c.call.phase == Phase::Variable {
                    p.ty.trim_end_matches("...")
                } else {
                    p.ty.as_str()
                };
                self.ty(c.id.file, method.owner, name, &bindings)
            })
            .collect();
        if c.call.phase == Phase::Variable
            && let Some(last) = types.last().cloned()
        {
            types.resize(arity, last);
        }
        types
    }
}
