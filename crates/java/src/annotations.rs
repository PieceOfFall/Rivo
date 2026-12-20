//! Source-level annotation arguments. No Java or Kotlin expression is run.
//! Split only at the top level so arrays, nested annotations and strings
//! containing commas keep their structure.
use rivo_syntax::{Annotation, Unit};
use std::borrow::Cow;

pub fn short(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

pub fn imported<'a>(unit: &'a Unit, name: &'a str) -> &'a str {
    if name.contains('.') {
        return name;
    }
    unit.imports
        .iter()
        .find(|i| i.alias.as_deref().unwrap_or_else(|| short(&i.path)) == name)
        .map_or(name, |i| i.path.as_str())
}

pub fn known(unit: &Unit, name: &str, scopes: &[&str]) -> bool {
    let path = imported(unit, name);
    !path.contains('.') || scopes.iter().any(|prefix| path.starts_with(prefix))
}

pub fn split(text: &str, delimiter: char) -> impl Iterator<Item = &str> {
    let mut quote = None;
    let mut escaped = false;
    let mut depth = 0usize;
    text.split(move |ch| {
        if escaped {
            escaped = false;
            return false;
        }
        if let Some(q) = quote {
            if ch == '\\' {
                escaped = true
            } else if ch == q {
                quote = None
            }
            return false;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' | '[' | '{' => depth = depth.saturating_add(1),
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            c if c == delimiter && depth == 0 => return true,
            _ => {}
        }
        false
    })
    .map(str::trim)
    .filter(|s| !s.is_empty())
}

pub fn arguments(annotation: &Annotation) -> impl Iterator<Item = (&str, &str)> {
    split(&annotation.args, ',').map(|arg| {
        if let Some((key, value)) = arg.split_once('=')
            && key.trim().chars().all(|c| c.is_alphanumeric() || c == '_')
        {
            return (key.trim(), value.trim());
        }
        ("value", arg)
    })
}

pub fn entries<'a>(attr: &'a Annotation, keys: &'a [&'a str]) -> impl Iterator<Item = &'a str> {
    arguments(attr)
        .filter(move |(key, _)| keys.contains(key))
        .flat_map(|(_, value)| {
            let array = value
                .strip_prefix('{')
                .and_then(|v| v.strip_suffix('}'))
                .or_else(|| value.strip_prefix('[').and_then(|v| v.strip_suffix(']')))
                .or_else(|| {
                    value
                        .strip_prefix("arrayOf(")
                        .and_then(|v| v.strip_suffix(')'))
                })
                .unwrap_or(value);
            split(array, ',')
        })
}

pub fn literal(raw: &str) -> Option<Cow<'_, str>> {
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    if inner.contains(['"', '\\']) {
        serde_json::from_str::<String>(raw).ok().map(Cow::Owned)
    } else {
        Some(Cow::Borrowed(inner))
    }
}

pub fn strings(annotation: &Annotation, keys: &[&str]) -> Vec<String> {
    entries(annotation, keys)
        .filter_map(literal)
        .map(Cow::into_owned)
        .collect()
}

pub fn first(annotation: &Annotation, keys: &[&str]) -> Option<String> {
    entries(annotation, keys)
        .filter_map(literal)
        .find(|s| !s.is_empty())
        .map(Cow::into_owned)
}

pub fn named<'a>(attrs: &'a [Annotation], name: &str) -> Option<&'a Annotation> {
    attrs.iter().find(|a| short(&a.name) == name)
}

mod nullability;
pub use nullability::NullDefault;
