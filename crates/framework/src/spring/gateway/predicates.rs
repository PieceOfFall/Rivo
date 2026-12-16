//! Three-state predicates. Request headers, cookies, IP ranges and custom
//! code are deliberately left conditional when no inputs establish a match.
use super::{Request, configuration::Spec};
use crate::spring::routes::path::captures;
use anyhow::{Result, ensure};
use std::collections::BTreeMap;

pub(super) type Variables = BTreeMap<String, String>;

fn patterns(
    spec: &Spec,
    input: &str,
    host: bool,
    variables: &mut Variables,
) -> Result<Option<bool>> {
    let mut list = spec.values("patterns");
    ensure!(list.len() <= 128, "Too many Gateway path patterns");
    let mut trailing = spec
        .get("matchtrailingslash", usize::MAX)
        .or_else(|| spec.get("matchoptionaltrailingseparator", usize::MAX))
        .unwrap_or("true");
    if !host && matches!(list.last(), Some(&"true" | &"false")) {
        trailing = list.pop().unwrap();
    }
    if list.is_empty() || !matches!(trailing, "true" | "false") {
        return Ok(None);
    }
    let value = if host {
        input.to_ascii_lowercase().replace('.', "/")
    } else {
        input.to_owned()
    };
    let mut uncertain = false;
    for part in list {
        if part.contains("${") || part.contains("#{") || (!host && !part.starts_with('/')) {
            uncertain = true;
            continue;
        }
        let path = if host {
            part.to_ascii_lowercase().replace('.', "/")
        } else {
            part.to_owned()
        };
        let trimmed = value
            .strip_suffix('/')
            .filter(|_| !host && trailing == "true" && value != "/");
        for candidate in std::iter::once(value.as_str()).chain(trimmed) {
            // A trailing catch-all also consumes zero path segments.
            for pat in std::iter::once(path.as_str()).chain(path.strip_suffix("/**")) {
                match captures(pat, candidate) {
                    Ok(Some(values)) => {
                        for (name, value) in values {
                            variables
                                .insert(name, if host { value.replace('/', ".") } else { value });
                        }
                        return Ok(Some(true));
                    }
                    Ok(None) => {}
                    Err(_) => uncertain = true,
                }
            }
        }
    }
    Ok((!uncertain).then_some(false))
}

pub(super) fn evaluate(
    spec: &Spec,
    query: &Request<'_>,
    variables: &mut Variables,
) -> Result<Option<bool>> {
    match spec.name.to_ascii_lowercase().as_str() {
        "path" => {
            if let Some(path) = query.path {
                patterns(spec, path, false, variables)
            } else {
                Ok(None)
            }
        }
        "host" => {
            if let Some(host) = query.host {
                patterns(spec, host, true, variables)
            } else {
                Ok(None)
            }
        }
        "method" => {
            let Some(method) = query.method else {
                return Ok(None);
            };
            let methods = spec.values("methods");
            if methods.iter().any(|name| name.eq_ignore_ascii_case(method)) {
                Ok(Some(true))
            } else if methods.is_empty()
                || methods
                    .iter()
                    .any(|name| !name.bytes().all(|b| b.is_ascii_alphabetic()))
            {
                Ok(None)
            } else {
                Ok(Some(false))
            }
        }
        _ => Ok(None),
    }
}
