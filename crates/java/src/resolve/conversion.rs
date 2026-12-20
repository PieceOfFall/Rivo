//! Java method-invocation conversion costs and platform ancestry.
mod bounds;
use super::{Resolver, Ty, types::Identity};

pub(super) fn unbox(s: &str) -> &str {
    match s {
        "Boolean" => "boolean",
        "Byte" => "byte",
        "Short" => "short",
        "Character" => "char",
        "Integer" => "int",
        "Long" => "long",
        "Float" => "float",
        "Double" => "double",
        v => v,
    }
}
fn widening(from: &str, to: &str) -> Option<u32> {
    if from == to {
        return Some(0);
    }
    let promoted: &[&str] = match from {
        "byte" => &["short", "int", "long", "float", "double"],
        "short" | "char" => &["int", "long", "float", "double"],
        "int" => &["long", "float", "double"],
        "long" => &["float", "double"],
        "float" => &["double"],
        _ => return None,
    };
    promoted.iter().position(|v| *v == to).map(|d| d as u32 + 1)
}

impl Resolver<'_> {
    /// Strip matching dimensions in one step. Primitive leaf components are
    /// invariant. Additional array dimensions are themselves references.
    fn array_conversion(&self, from: &Ty, to: &Ty, release: Option<u16>) -> Option<u32> {
        if from.dims < to.dims {
            return None;
        }
        if from.dims > to.dims {
            return match to.name.as_str() {
                "Object" => Some(6),
                "Cloneable" | "java.io.Serializable" => Some(5),
                _ => None,
            };
        }
        if from.name == to.name {
            return Some(1);
        }
        if from.primitive_element() || to.primitive_element() {
            return None;
        }
        let mut item = from.clone();
        let mut expected = to.clone();
        item.dims = 0;
        expected.dims = 0;
        self.conversion_at(&item, &expected, release)
            .map(|rank| rank.min(6))
    }

    pub(super) fn conversion(&self, from: &Ty, to: &Ty) -> Option<u32> {
        self.conversion_at(from, to, None)
    }

    pub(super) fn conversion_at(&self, from: &Ty, to: &Ty, release: Option<u16>) -> Option<u32> {
        if from.unknown() || to.unknown() {
            return Some(64);
        }
        if from == to {
            return Some(0);
        }
        if from.name == "<null>" {
            return (!to.primitive()).then_some(if to.name == "Object" { 7 } else { 1 });
        }
        if from.name == "<lambda>" {
            return (!to.primitive()).then_some(48);
        }
        if to.name == "Object" && to.dims == 0 {
            return Some(if from.primitive() { 15 } else { 7 });
        }
        if from.dims > 0 || to.dims > 0 {
            return self.array_conversion(from, to, release);
        }
        if to.identity == Identity::Capture {
            return self.conversion_at(from, to.args.get(1)?, release);
        }
        if from.identity == Identity::Capture {
            return self.conversion_at(&from.args[0], to, release);
        }
        if to.identity == Identity::Intersection {
            return to.args.iter().try_fold(0, |cost, bound| {
                self.conversion_at(from, bound, release)
                    .map(|c| cost.max(c))
            });
        }
        if from.identity == Identity::Intersection {
            return from
                .args
                .iter()
                .filter_map(|bound| self.conversion_at(bound, to, release))
                .min();
        }
        if from.name == to.name {
            return Some(1);
        }
        if from.primitive() && to.primitive() {
            return widening(&from.name, &to.name);
        }
        if from.primitive() && from.boxed().name == to.name {
            return Some(10);
        }
        if to.primitive() {
            return widening(unbox(&from.name), &to.name).map(|n| 10 + n);
        }
        if from.primitive() {
            return self
                .reference_distance(&from.boxed(), to, release)
                .map(|_| 12);
        }
        self.reference_distance(from, to, release)
    }

    fn reference_distance(&self, from: &Ty, to: &Ty, release: Option<u16>) -> Option<u32> {
        if self.class(from).is_none() {
            return (self.class(to).is_none()
                && rivo_java_se::reference_assignable(&from.name, &to.name, release)
                    == Some(true))
            .then_some(3);
        }
        let target = self.class(to);
        for (id, ty, depth) in self.lineage(from) {
            if Some(id) == target {
                return Some((depth + 1).min(6));
            }
            if target.is_none() {
                for parent in self.immediate_parents(id, &ty) {
                    if parent.name == to.name
                        || (self.class(&parent).is_none()
                            && rivo_java_se::reference_assignable(&parent.name, &to.name, release)
                                == Some(true))
                    {
                        return Some((depth + 2).min(6));
                    }
                }
            }
        }
        None
    }

    // Called after an ordinary conversion failed. Avoid treating absence
    // from a partial platform graph as proof of incompatible types.
    pub(super) fn undecided_platform(&self, from: &Ty, to: &Ty, release: Option<u16>) -> bool {
        from.dims == to.dims
            && !from.primitive_element()
            && !to.primitive_element()
            && self.class(from).is_none()
            && self.class(to).is_none()
            && rivo_java_se::is_platform_type(&from.name)
            && rivo_java_se::is_platform_type(&to.name)
            && rivo_java_se::reference_assignable(&from.name, &to.name, release).is_none()
    }
}
