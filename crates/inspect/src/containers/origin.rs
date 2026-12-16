//! Facts about Java SE construction, before any mutations or escapes.
use super::Family;
use crate::{flow::children, source::constructor};
use rivo_java::Resolver;
use rivo_syntax::Expr;
use tree_sitter::Node;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Seed {
    Empty,
    Copied,
    Immutable,
}

#[derive(Clone, Copy)]
pub(super) struct Origin {
    pub family: Family,
    pub seed: Seed,
}

pub(super) fn resolve(r: &mut Resolver<'_>, file: u32, expr: Node<'_>) -> Option<Origin> {
    match expr.kind() {
        "object_creation_expression" => {
            if children(expr).any(|c| c.kind() == "class_body") {
                return None;
            }
            let id = constructor(r.db, file, expr.child_by_field_name("type")?)?;
            let api = r.api_method(id, None)?;
            if !api.owner.starts_with("java.util.") {
                return None;
            }
            let release = r.db.release(file);
            let family = Family::platform(&api.owner, release)?;
            // A capacity, load factor or concurrency level can't supply contents.
            // A copy could be empty, so its size becomes known only after clear.
            let seed = if api
                .params
                .iter()
                .all(|t| matches!(t.as_str(), "int" | "float" | "boolean"))
            {
                Seed::Empty
            } else if api
                .params
                .iter()
                .any(|p| Family::platform(p, release) == Some(family))
            {
                Seed::Copied
            } else {
                return None;
            };
            Some(Origin { family, seed })
        }
        "method_invocation" => {
            let name = expr.child_by_field_name("name")?;
            let id = r.db.reference_at(file, name.start_byte() as u32)?;
            let reference = r.db.reference(id);
            if !(reference.name.starts_with("empty") || reference.name.as_str() == "of")
                || !reference.args.is_empty()
                || reference.receiver == Expr::Unqualified && r.definition(id).is_some()
            {
                return None;
            }
            let api = r.api_method(id, None)?;
            if !api.is_static {
                return None;
            }
            let family = match (api.owner.as_str(), api.name.as_str()) {
                (
                    "java.util.Collections",
                    "emptyList" | "emptySet" | "emptySortedSet" | "emptyNavigableSet",
                )
                | ("java.util.List" | "java.util.Set", "of") => Some(Family::Collection),
                ("java.util.Collections", "emptyMap" | "emptySortedMap" | "emptyNavigableMap")
                | ("java.util.Map", "of") => Some(Family::Map),
                _ => None,
            }?;
            Some(Origin {
                family,
                seed: Seed::Immutable,
            })
        }
        _ => None,
    }
}
