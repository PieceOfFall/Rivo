//! Resolve annotation names at their own declarations, including binary overlays.
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::{Annotation, Kind};
use std::collections::HashSet;

pub(crate) fn resolved(r: &Resolver<'_>, name: &str) -> bool {
    matches!(r.db.types_named(name), [id] if r.db.symbol(*id).kind == Kind::Annotation)
}

pub(crate) fn qualified(r: &Resolver<'_>, id: SymbolId, annotation: &Annotation) -> String {
    let unit = r.db.unit(id.file);
    let name = rivo_java::annotations::imported(unit, &annotation.name);
    if name.contains('.') {
        name.to_owned()
    } else {
        r.canonical_type(id, name)
    }
}

pub(crate) fn meta_matches(r: &Resolver<'_>, name: &str, matches: impl Fn(&str) -> bool) -> bool {
    if matches(name) {
        return true;
    }
    let [start] = r.db.types_named(name) else {
        return false;
    };
    let mut pending = vec![*start];
    let mut seen = HashSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        if seen.len() > 128 {
            break;
        }
        let declaration = r.db.symbol(id);
        if declaration.kind != Kind::Annotation {
            continue;
        }
        for a in declaration.annotations.iter().take(128) {
            let meta = qualified(r, id, a);
            if matches(&meta) {
                return true;
            }
            if let [next] = r.db.types_named(&meta)
                && pending.len() < 128
            {
                pending.push(*next);
            }
        }
    }
    false
}
