//! Match the path portion of a request to a Spring template. The templates
//! are project data. Regex construction has a bounded size and no backtracking.
use anyhow::{Context, Result, ensure};
use regex::RegexBuilder;
use std::collections::BTreeMap;

pub(super) fn join(prefix: &str, local: &str) -> String {
    let base = prefix.trim_matches('/');
    let sub = local.trim_start_matches('/');
    if base.is_empty() {
        return format!("/{sub}");
    }
    if local.is_empty() {
        return format!("/{base}");
    }
    format!("/{base}/{sub}")
}

pub(super) fn matches(template: &str, path: &str) -> Result<bool> {
    if template == path {
        return Ok(true);
    }
    if !template.contains(['{', '*', '?']) {
        return Ok(false);
    }
    Ok(compile(template, None)?.is_some_and(|re| re.is_match(path)))
}

pub(in crate::spring) fn captures(
    template: &str,
    path: &str,
) -> Result<Option<BTreeMap<String, String>>> {
    let mut names = Vec::new();
    let re = compile(template, Some(&mut names))?.context("Invalid path pattern")?;
    let Some(caps) = re.captures(path) else {
        return Ok(None);
    };
    let mut output = BTreeMap::new();
    for (n, name) in names.into_iter().enumerate() {
        if let Some(value) = caps.name(&format!("rivo{n}")) {
            output.insert(name, value.as_str().into());
        }
    }
    Ok(Some(output))
}

fn compile(template: &str, mut names: Option<&mut Vec<String>>) -> Result<Option<regex::Regex>> {
    ensure!(template.len() <= 2048, "HTTP route template too long");
    let mut pattern = String::from("^");
    let mut text = template;
    while let Some(start) = text.find(['{', '*', '?']) {
        pattern.push_str(&regex::escape(&text[..start]));
        text = &text[start..];
        if text.starts_with('{') {
            let mut depth = 0usize;
            let mut escaped = false;
            let Some((end, _)) = text.char_indices().find(|(_, c)| {
                if escaped {
                    escaped = false;
                    return false;
                }
                match c {
                    '\\' => escaped = true,
                    '{' => depth += 1,
                    '}' => {
                        depth = depth.saturating_sub(1);
                        return depth == 0;
                    }
                    _ => {}
                }
                false
            }) else {
                return Ok(None);
            };
            let var = &text[1..end];
            let constraint = var
                .split_once(':')
                .map(|(_, r)| r)
                .unwrap_or_else(|| if var.starts_with('*') { ".*" } else { "[^/]+" });
            if let Some(vars) = names.as_deref_mut() {
                let name = var
                    .split(':')
                    .next()
                    .unwrap_or_default()
                    .trim_start_matches('*');
                ensure!(
                    !name.is_empty() && vars.len() < 64,
                    "Invalid route variable"
                );
                pattern.push_str(&format!("(?P<rivo{}>", vars.len()));
                vars.push(name.into());
            } else {
                pattern.push_str("(?:");
            }
            pattern.push_str(constraint);
            pattern.push(')');
            text = &text[end + 1..];
        } else if let Some(s) = text.strip_prefix("**") {
            pattern.push_str(".*");
            text = s;
        } else {
            pattern.push_str(if text.starts_with('?') {
                "[^/]"
            } else {
                "[^/]*"
            });
            text = &text[1..];
        }
    }
    pattern.push_str(&regex::escape(text));
    pattern.push('$');
    Ok(RegexBuilder::new(&pattern)
        .size_limit(256 * 1024)
        .dfa_size_limit(512 * 1024)
        .build()
        .ok())
}

/// Rank paths using Spring's literal, capture, wildcard and catch-all
/// preferences. A variable name's spelling must not affect precedence.
pub(super) fn specificity(path: &str) -> (bool, usize, std::cmp::Reverse<usize>) {
    let mut depth = 0usize;
    let (mut literal, mut score) = (0, 0);
    for c in path.chars() {
        match c {
            '{' => {
                if depth == 0 {
                    score += 1;
                }
                depth += 1;
            }
            '}' => depth = depth.saturating_sub(1),
            '*' | '?' if depth == 0 => score += 100,
            _ if depth == 0 => literal += 1,
            _ => {}
        }
    }
    (
        path.contains("**") || path.contains("{*"),
        score,
        std::cmp::Reverse(literal),
    )
}
