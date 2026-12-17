//! JVM parameters are optional. Prefer MethodParameters, then local slots
//! live at entry. Derive distinct Java names when metadata was stripped.
use crate::classfile::view::Method;
use rivo_syntax::Symbol;
use std::collections::HashSet;

fn valid(s: &str) -> bool {
    !s.is_empty()
        && s.len() < 256
        && s != "this"
        && !s.starts_with(|c: char| c.is_ascii_digit())
        && s.chars()
            .all(|c| c == '_' || c == '$' || c.is_alphanumeric())
}
fn suggest(ty: &str) -> String {
    let raw = ty.trim_end_matches("...").trim_end_matches("[]");
    let key = raw
        .split('<')
        .next()
        .unwrap_or(raw)
        .rsplit('.')
        .next()
        .unwrap_or(raw);
    let mut result = match key {
        "String" | "short" => "s".into(),
        "int" => "i".into(),
        "long" => "l".into(),
        "byte" => "b".into(),
        "boolean" => "b".into(),
        "float" => "v".into(),
        "double" => "v".into(),
        "char" => "c".into(),
        s if valid(s) => {
            let end = s.chars().next().map_or(0, char::len_utf8);
            s[..end].to_lowercase() + &s[end..]
        }
        _ => "value".into(),
    };
    if raw != ty {
        result = match key {
            "short" | "int" | "long" | "byte" | "boolean" | "float" | "double" | "char" => {
                format!("{key}s")
            }
            "String" => "strings".into(),
            _ => result + "s",
        };
    }
    result
}

pub(crate) fn assign(member: &mut Symbol, info: &Method<'_>) {
    assign_visible(member, info, 0, |_| {})
}

pub(crate) fn assign_visible(
    member: &mut Symbol,
    info: &Method<'_>,
    hidden: usize,
    mut inferred: impl FnMut(u8),
) {
    let mut used = HashSet::new();
    let mut slot = hidden + usize::from(!member.has_flag("static"));
    for (i, p) in member.params.iter_mut().enumerate() {
        let base = info
            .parameters
            .get(i + hidden)
            .copied()
            .flatten()
            .or_else(|| {
                info.variables
                    .iter()
                    .find(|(n, _)| *n == slot)
                    .map(|(_, v)| *v)
            })
            .filter(|s| valid(s))
            .map_or_else(
                || {
                    if let Ok(i) = u8::try_from(i) {
                        inferred(i);
                    }
                    suggest(&p.ty)
                },
                str::to_owned,
            );
        slot += if matches!(p.ty.as_str(), "long" | "double") {
            2
        } else {
            1
        };
        p.name.clone_from(&base);
        let mut suffix = 1;
        while !used.insert(p.name.clone()) {
            p.name = format!("{base}{suffix}");
            suffix += 1;
        }
    }
}
