//! MethodUtils.findAnnotationInTree stops at the containing file. On a
//! class AnnotationUtil searches its entire supertype hierarchy.
use super::{Resolver, SymbolId, qualified};
use std::collections::HashSet;

fn annotated(r: &Resolver<'_>, id: SymbolId) -> bool {
    r.db.symbol(id).annotations.iter().any(|annotation| {
        rivo_java::annotations::short(&annotation.name) == "CanIgnoreReturnValue"
            && matches!(
                qualified(r, id, annotation).as_str(),
                "org.assertj.core.util.CanIgnoreReturnValue"
                    | "org.assertj.core.annotation.CanIgnoreReturnValue"
                    | "com.google.errorprone.annotations.CanIgnoreReturnValue"
            )
    })
}

pub(super) fn can_ignore(r: &Resolver<'_>, id: SymbolId) -> bool {
    if annotated(r, id) {
        return true;
    }
    // Methods with a super signature are excluded independently.
    if !r.db.symbol(id).kind.is_type() {
        return false;
    }
    let mut pending = vec![id];
    let mut seen = HashSet::new();
    while let Some(next) = pending.pop() {
        if !seen.insert(next) {
            continue;
        }
        if seen.len() > 128 {
            return false;
        }
        if next != id && annotated(r, next) {
            return true;
        }
        if !r.db.symbol(next).parents.is_empty() {
            for (_, parent) in r.direct_super_types(next) {
                if let Some(parent) = parent
                    && pending.len() < 128
                {
                    pending.push(parent);
                }
            }
        }
    }
    false
}
