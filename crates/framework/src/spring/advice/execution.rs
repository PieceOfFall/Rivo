//! A restricted AspectJ signature matcher. Each wildcard is translated
//! independently. Unrecognized patterns are never treated as matches.
use crate::annotations::short;
use regex::{Regex, RegexBuilder};
use rivo_java::{Resolver, SymbolId};

struct Pattern {
    regex: Regex,
    simple: bool,
}

impl Pattern {
    fn parse(input: &str) -> Option<Self> {
        if input.is_empty()
            || input.len() > 512
            || !input
                .chars()
                .all(|c| c.is_alphanumeric() || "_$.*".contains(c))
        {
            return None;
        }
        let mut pattern = String::from("^");
        let mut chars = input.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '.' if chars.peek() == Some(&'.') => {
                    chars.next();
                    pattern.push_str(r"(?:\.[^.]+)*\.");
                }
                '.' => pattern.push_str(r"\."),
                '*' => pattern.push_str("[^.]*"),
                '$' => pattern.push_str(r"\$"),
                _ => pattern.push(c),
            }
        }
        pattern.push('$');
        let regex = RegexBuilder::new(&pattern)
            .size_limit(128 * 1024)
            .dfa_size_limit(64 * 1024)
            .build()
            .ok()?;
        Some(Self {
            regex,
            simple: !input.contains('.'),
        })
    }
    fn test(&self, name: &str) -> bool {
        self.regex
            .is_match(if self.simple { short(name) } else { name })
    }
}

pub(super) struct Signature {
    visibility: Option<String>,
    result: Option<Pattern>,
    owner: Option<Pattern>,
    name: Option<Pattern>,
    params: Option<Vec<Pattern>>,
}

impl Signature {
    pub(super) fn within(input: &str) -> Option<Self> {
        Some(Self {
            visibility: None,
            result: None,
            owner: Some(Pattern::parse(input)?),
            name: None,
            params: None,
        })
    }
    pub(super) fn parse(input: &str) -> Option<Self> {
        let (signature, args) = input.strip_suffix(')')?.split_once('(')?;
        let parts = signature.split_whitespace().collect::<Vec<_>>();
        let (visibility, result, path) = match parts.as_slice() {
            [modif @ ("public" | "private" | "protected"), ty, name] => {
                (Some(modif.to_string()), *ty, *name)
            }
            [ty, name] => (None, *ty, *name),
            _ => return None,
        };
        let (owner, name) = match path.rsplit_once('.') {
            Some((owner, name)) if owner.ends_with('.') => {
                (Some(Pattern::parse(&format!("{owner}.*"))?), name)
            }
            Some((owner, name)) => (Some(Pattern::parse(owner)?), name),
            None => (None, path),
        };
        let params = match args.trim() {
            ".." => None,
            "" => Some(vec![]),
            v => Some(
                v.split(',')
                    .map(|v| Pattern::parse(v.trim()))
                    .collect::<Option<Vec<_>>>()?,
            ),
        };
        Some(Self {
            visibility,
            result: Some(Pattern::parse(result)?),
            owner,
            name: Some(Pattern::parse(name)?),
            params,
        })
    }

    pub(super) fn matches(&self, r: &Resolver<'_>, id: SymbolId, class: SymbolId) -> bool {
        let db = r.db;
        let s = db.symbol(id);
        if self.visibility.as_ref().is_some_and(|v| !s.has_flag(v))
            || self.name.as_ref().is_some_and(|re| !re.test(&s.name))
            || self
                .owner
                .as_ref()
                .is_some_and(|re| !re.test(&db.fqn(class)))
            || self
                .result
                .as_ref()
                .is_some_and(|re| !re.test(&r.type_name(id, &s.ty)))
        {
            return false;
        }
        self.params.as_ref().is_none_or(|ps| {
            ps.len() == s.params.len()
                && ps
                    .iter()
                    .zip(&s.params)
                    .all(|(re, p)| re.test(&r.type_name(id, &p.ty)))
        })
    }
}
