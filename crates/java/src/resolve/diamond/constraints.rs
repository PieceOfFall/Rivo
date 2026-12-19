//! Compare parameterizations after following the inheritance path from
//! the constructed class to its target, or from an argument to its formal.
//! A capture has its own identity even if its upper bound is denotable.
use super::{Identity, Resolver, Ty, Variance};

#[derive(Clone, Copy)]
enum Relation {
    Equal,
    Lower,
    Upper,
}

#[derive(Default)]
struct Bounds {
    equal: Option<Ty>,
    lower: Vec<Ty>,
    upper: Vec<Ty>,
    capture: bool,
}

pub(super) struct Constraints {
    slots: Vec<Bounds>,
    release: Option<u16>,
    remaining: usize,
}

impl Constraints {
    pub fn new(count: usize, release: Option<u16>) -> Self {
        Self {
            slots: (0..count).map(|_| Bounds::default()).collect(),
            release,
            remaining: 1024,
        }
    }

    pub fn target(&mut self, r: &Resolver<'_>, template: &Ty, expected: &Ty) -> Option<()> {
        let projected = r.projected_super(template, &expected.name, self.release)?;
        if projected.args.len() != expected.args.len() {
            return None;
        }
        for (formal, actual) in projected.args.iter().zip(&expected.args) {
            let relation = match actual.variance {
                Variance::Any => continue,
                Variance::Exact => Relation::Equal,
                Variance::Extends => Relation::Upper,
                Variance::Super => Relation::Lower,
            };
            let mut value = actual.clone();
            value.variance = Variance::Exact;
            self.reduce(r, formal, &value, relation)?;
        }
        Some(())
    }

    pub fn argument(&mut self, r: &Resolver<'_>, formal: &Ty, actual: &Ty) -> Option<()> {
        if actual.name == "<null>" {
            return Some(());
        }
        self.reduce(r, formal, actual, Relation::Lower)
    }

    fn reduce(
        &mut self,
        r: &Resolver<'_>,
        formal: &Ty,
        actual: &Ty,
        relation: Relation,
    ) -> Option<()> {
        self.remaining = self.remaining.checked_sub(1)?;
        if formal.variance == Variance::Any {
            return Some(());
        }
        if let Identity::MethodParameter(index) = formal.identity {
            let slot = self.slots.get_mut(index as usize)?;
            if actual.unknown() || actual.name.starts_with('<') {
                return None;
            }
            let mut item = actual.clone();
            item.dims = item.dims.checked_sub(formal.dims)?;
            if item.variance != Variance::Exact || item.identity == Identity::Capture {
                if matches!(relation, Relation::Equal) {
                    return None;
                }
                slot.capture = true;
                item.variance = Variance::Exact;
            }
            let item = item.boxed();
            match relation {
                Relation::Equal => {
                    if slot.equal.as_ref().is_some_and(|prev| *prev != item) {
                        return None;
                    }
                    slot.equal = Some(item);
                }
                Relation::Lower => slot.lower.push(item),
                Relation::Upper => slot.upper.push(item),
            }
            return Some(());
        }
        if formal.args.is_empty() {
            return Some(());
        }
        let projected = r.projected_super(actual, &formal.name, self.release)?;
        if projected.args.len() != formal.args.len() {
            return None;
        }
        for (parameter, input) in formal.args.iter().zip(&projected.args) {
            let edge = match parameter.variance {
                Variance::Any => continue,
                Variance::Exact => Relation::Equal,
                Variance::Extends => Relation::Lower,
                Variance::Super => Relation::Upper,
            };
            self.reduce(r, parameter, input, edge)?;
        }
        Some(())
    }

    pub fn equivalent(&self, r: &Resolver<'_>, written: &[Ty], declared: &[Vec<Ty>]) -> bool {
        let assignable = |a: &Ty, b: &Ty| {
            !a.unknown() && !b.unknown() && r.conversion_at(a, b, self.release).is_some()
        };
        self.slots
            .iter()
            .zip(written)
            .zip(declared)
            .all(|((slot, expected), upper)| {
                let satisfies = |value: &Ty| {
                    slot.lower.iter().all(|lower| assignable(lower, value))
                        && slot
                            .upper
                            .iter()
                            .chain(upper)
                            .all(|bound| assignable(value, bound))
                };
                if let Some(value) = &slot.equal {
                    return expected == value && satisfies(value);
                }
                // A captured argument can satisfy a constraint supplied by
                // the assignment. On its own it is a distinct inference result.
                if slot.capture {
                    return false;
                }
                if !slot.lower.is_empty() {
                    // Only use a least upper bound that is itself present in
                    // the input constraints. Other joins need full inference.
                    return slot.lower.contains(expected) && satisfies(expected);
                }
                if upper.is_empty() && slot.upper.is_empty() {
                    return *expected == Ty::named("Object");
                }
                slot.upper
                    .iter()
                    .chain(upper)
                    .any(|bound| bound == expected)
                    && satisfies(expected)
            })
    }
}
