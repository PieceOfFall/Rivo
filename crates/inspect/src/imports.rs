use rivo_syntax::{Lang, Unit};
use std::collections::HashSet;

/// Imports that can be removed without resolving a star import or evaluating
/// an implicit Kotlin operator. The source is consulted for doc links.
pub fn unnecessary_imports(unit: &Unit, text: &str) -> Vec<(usize, &'static str)> {
    let names: HashSet<_> = unit.refs.iter().map(|r| r.name.as_str()).collect();
    let has_star = unit.imports.iter().any(|i| i.path.ends_with(".*"));
    // Parser recovery may skip a type annotation on an ellipsis. Keep
    // its import, even when this is the only use of the annotation.
    let annotations: HashSet<_> = if unit.lang == Lang::Java && text.contains("...") {
        text.split('@')
            .skip(1)
            .map(|s| {
                s.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
                    .next()
                    .unwrap_or_default()
            })
            .collect()
    } else {
        HashSet::new()
    };
    let docs: Vec<_> = text
        .lines()
        .map(str::trim_start)
        .filter(|s| s.starts_with("/**") || s.starts_with('*') || s.starts_with("///"))
        .collect();
    let mut seen = HashSet::new();
    let mut unused = vec![];
    for (index, import) in unit.imports.iter().enumerate() {
        if !seen.insert((&import.path, import.is_static, &import.alias)) {
            unused.push((index, "Duplicate import statement"));
            continue;
        }
        let Some((package, name)) = import.path.rsplit_once('.') else {
            continue;
        };
        if name == "*" {
            continue;
        }
        if unit.lang == Lang::Java && !import.is_static && !has_star && package == unit.package {
            unused.push((index, "Redundant import statement"));
            continue;
        }
        let effective = import.alias.as_deref().unwrap_or(name);
        if unit.lang == Lang::Kotlin && !effective.starts_with(char::is_uppercase) {
            continue;
        }
        if !names.contains(effective)
            && !annotations.contains(effective)
            && !docs.iter().any(|s| s.contains(effective))
        {
            unused.push((index, "Unused import statement"));
        }
    }
    unused
}
