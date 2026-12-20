//! PsiMethodCallExpressionImpl.TypeEvaluator and GenericsUtil. The type
//! of a call may survive multi-resolution even when no declaration wins.
use super::{Identity, MAX_TYPE_NODES, Resolver, Ty, Variance};

struct Join<'a, 'db> {
    resolver: &'a Resolver<'db>,
    release: Option<u16>,
    left: usize,
    depth: u8,
}

impl Resolver<'_> {
    pub(in crate::resolve) fn call_result<'a>(
        &self,
        file: u32,
        mut results: impl Iterator<Item = &'a Ty>,
    ) -> Ty {
        let Some(first) = results.next() else {
            return Ty::default();
        };
        let mut join = Join {
            resolver: self,
            release: self.db.release(file),
            left: MAX_TYPE_NODES,
            depth: 0,
        };
        results
            .try_fold(first.clone(), |acc, value| {
                if acc.unknown() || value.unknown() {
                    None
                } else if &acc == value {
                    Some(acc)
                } else if acc.primitive() || value.primitive() {
                    None
                } else {
                    join.lub(&acc, value)
                        .filter(|ty| ty.size() <= MAX_TYPE_NODES)
                }
            })
            .unwrap_or_default()
    }
}

impl Join<'_, '_> {
    fn lub(&mut self, a: &Ty, b: &Ty) -> Option<Ty> {
        self.left = self.left.checked_sub(1)?;
        if self.depth >= 24 {
            return None;
        }
        if a == b {
            return Some(a.clone());
        }
        self.depth += 1;
        let value = self.join(a.read_bound(), b.read_bound());
        self.depth -= 1;
        value
    }

    fn join(&mut self, a: &Ty, b: &Ty) -> Option<Ty> {
        if a.unknown() || b.unknown() {
            return None;
        }
        if a.name == "<null>" {
            return Some(b.clone());
        }
        if b.name == "<null>" {
            return Some(a.clone());
        }
        if a.dims > 0 && b.dims > 0 {
            let (mut x, mut y) = (a.clone(), b.clone());
            x.dims -= 1;
            y.dims -= 1;
            if (x.primitive() || y.primitive()) && x != y {
                return Some(self.array_bases());
            }
            let mut joined = self.lub(&x, &y)?;
            joined.dims += 1;
            return Some(joined);
        }
        if a.dims != 0 {
            return self.lub(&self.array_bases(), b);
        }
        if b.dims != 0 {
            return self.lub(a, &self.array_bases());
        }
        if a.identity == Identity::Intersection || b.identity == Identity::Intersection {
            let (x, y) = if a.identity == Identity::Intersection {
                (a, b)
            } else {
                (b, a)
            };
            let mut bounds = Vec::new();
            for bound in &x.args {
                let common = self.lub(bound, y)?;
                if common.identity == Identity::Intersection {
                    bounds.extend(common.args);
                } else if common.name != "Object" {
                    bounds.push(common);
                }
                if bounds.len() > 64 {
                    return None;
                }
            }
            return Some(self.resolver.intersection(bounds, self.release));
        }
        if a.name == b.name && a.identity == b.identity {
            return self.combine(a, b);
        }
        let resolver = self.resolver;
        let mut bounds = Vec::new();
        let right = resolver.lineage(b);
        for (id, x, _) in resolver.lineage(a) {
            if let Some((_, y, _)) = right.iter().find(|(other, _, _)| *other == id) {
                bounds.push(self.combine(&x, y)?);
            }
        }
        if bounds.is_empty() {
            for (sub, sup) in [(a, b), (b, a)] {
                if let Some(ty) = resolver.projected_super(sub, &sup.name, self.release) {
                    return self.combine(&ty, sup);
                }
            }
        }
        Some(resolver.intersection(bounds, self.release))
    }

    fn array_bases(&self) -> Ty {
        self.resolver.intersection(
            vec![Ty::named("Cloneable"), Ty::named("java.io.Serializable")],
            self.release,
        )
    }

    fn combine(&mut self, a: &Ty, b: &Ty) -> Option<Ty> {
        if a == b {
            return Some(a.clone());
        }
        let mut out = a.clone();
        if a.args.len() != b.args.len() {
            out.args.clear();
        } else {
            for (x, y) in out.args.iter_mut().zip(&b.args) {
                if x != y {
                    *x = self.argument(x, y)?;
                }
            }
        }
        out.enclosing = match (&a.enclosing, &b.enclosing) {
            (Some(a), Some(b)) => Some(Box::new(self.lub(a, b)?)),
            _ => None,
        };
        Some(out)
    }

    fn argument(&mut self, x: &Ty, y: &Ty) -> Option<Ty> {
        let any = || Ty {
            variance: Variance::Any,
            ..Ty::default()
        };
        if x.variance == Variance::Any || y.variance == Variance::Any {
            return Some(any());
        }
        let (mut a, mut b) = (x.clone(), y.clone());
        a.variance = Variance::Exact;
        b.variance = Variance::Exact;
        if matches!(
            (x.variance, y.variance),
            (Variance::Super, Variance::Extends) | (Variance::Extends, Variance::Super)
        ) {
            return Some(if a == b { a } else { any() });
        }
        if x.variance == Variance::Super || y.variance == Variance::Super {
            let mut bound = self.resolver.intersection(vec![a, b], self.release);
            bound.variance = Variance::Super;
            return Some(bound);
        }
        let mut bound = self.lub(&a, &b)?;
        if bound.name == "Object" && bound.dims == 0 {
            return Some(any());
        }
        bound.variance = Variance::Extends;
        Some(bound)
    }
}
