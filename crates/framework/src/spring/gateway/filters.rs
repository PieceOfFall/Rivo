//! Simulate only filters with deterministic path semantics. Unknown filters
//! can change routing, so downstream handler resolution stops at that point.
use super::{configuration::Spec, predicates::Variables};
use regex::{Captures, RegexBuilder};

const MAX_PATH: usize = 4096;

fn strip(path: &str, n: usize) -> String {
    let segments = path
        .split('/')
        .filter(|s| !s.is_empty())
        .skip(n)
        .collect::<Vec<_>>();
    let mut result = format!("/{}", segments.join("/"));
    if result.len() > 1 && path.ends_with('/') {
        result.push('/');
    }
    result
}
fn set(template: &str, vars: &Variables) -> Option<String> {
    let mut path = String::new();
    let mut rest = template;
    while let Some((prefix, after)) = rest.split_once('{') {
        path.push_str(prefix);
        let (name, tail) = after.split_once('}')?;
        path.push_str(vars.get(name)?);
        if path.len() > MAX_PATH {
            return None;
        }
        rest = tail;
    }
    path.push_str(rest);
    Some(path)
}

// Java Matcher understands numbered captures and named captures. Translate
// only those forms, with a bound on expanded length even for empty matches.
fn expand(out: &mut String, caps: &Captures<'_>, replacement: &str) -> Option<()> {
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next()?),
            '$' => {
                let value = match chars.next()? {
                    '{' => {
                        let mut name = String::new();
                        loop {
                            match chars.next()? {
                                '}' => break,
                                ch if ch.is_ascii_alphanumeric() => name.push(ch),
                                _ => return None,
                            }
                        }
                        caps.name(&name)?.as_str()
                    }
                    ch if ch.is_ascii_digit() => {
                        let mut n = ch.to_digit(10)? as usize;
                        while let Some(d) = chars.peek().and_then(|d| d.to_digit(10)) {
                            let next = n * 10 + d as usize;
                            if next >= caps.len() {
                                break;
                            }
                            n = next;
                            chars.next();
                        }
                        if n >= caps.len() {
                            return None;
                        }
                        caps.get(n).map_or("", |m| m.as_str())
                    }
                    _ => return None,
                };
                out.push_str(value);
            }
            _ => out.push(c),
        }
        if out.len() > MAX_PATH {
            return None;
        }
    }
    Some(())
}
fn rewrite(path: &str, pattern: &str, replacement: &str) -> Option<String> {
    if pattern.len() > 2048 || pattern.is_empty() {
        return None;
    }
    let re = RegexBuilder::new(pattern)
        .size_limit(256 << 10)
        .dfa_size_limit(512 << 10)
        .build()
        .ok()?;
    let replacement = replacement.replace("$\\", "$");
    let mut output = String::new();
    let mut cursor = 0;
    for cap in re.captures_iter(path) {
        let m = cap.get(0)?;
        output.push_str(&path[cursor..m.start()]);
        expand(&mut output, &cap, &replacement)?;
        cursor = m.end();
    }
    output.push_str(&path[cursor..]);
    Some(output)
}

pub(super) fn apply(filter: &Spec, path: &str, vars: &Variables) -> Option<String> {
    let value = |key| filter.short().or_else(|| filter.get(key, 0));
    let next = match filter.name.to_ascii_lowercase().as_str() {
        "stripprefix" => strip(path, value("parts").unwrap_or("1").parse().ok()?),
        "prefixpath" => format!("{}{}", value("prefix")?, path),
        "setpath" => set(value("template")?, vars)?,
        "rewritepath" => {
            let (pattern, replacement) = if let Some(pair) = filter.short() {
                let (a, b) = pair.split_once(',')?;
                (a.trim(), b.trim())
            } else {
                (filter.get("regexp", 0)?, filter.get("replacement", 1)?)
            };
            rewrite(path, pattern, replacement)?
        }
        "addrequestheader"
        | "addresponseheader"
        | "removerequestheader"
        | "removeresponseheader"
        | "setrequestheader"
        | "setresponseheader"
        | "deduperesponseheader"
        | "addrequestparameter"
        | "removerequestparameter"
        | "preservehostheader"
        | "savesession"
        | "setstatus"
        | "requestheadersize"
        | "requestsize"
        | "tokenrelay"
        | "secureheaders"
        | "rewriteresponseheader" => path.into(),
        _ => return None,
    };
    (next.len() <= MAX_PATH
        && next.starts_with('/')
        && !next.contains(['?', '#', '{', '}', '$', '\r', '\n', '\\']))
    .then_some(next)
}
