//! Exact byte offsets for the identifier literals in @Mapping. Keep
//! constants, arbitrary Java expressions and annotation processors opaque.
use crate::annotations::{arguments, entries, imported, short, split};
use rivo_syntax::{Annotation, Symbol, Unit};

pub(super) fn attribute<'a>(
    u: &Unit,
    list: &'a [Annotation],
    name: &str,
) -> Option<&'a Annotation> {
    list.iter().find(|a| is(u, &a.name, name))
}

pub(crate) fn is(u: &Unit, raw: &str, name: &str) -> bool {
    if short(raw) != name {
        return false;
    }
    let path = imported(u, raw);
    if let Some(q) = path.strip_prefix("org.mapstruct.") {
        return q == name;
    }
    path == name
        && u.imports
            .iter()
            .any(|i| !i.is_static && i.path == "org.mapstruct.*")
        && !u.symbols.iter().any(|s| s.kind.is_type() && s.name == name)
}

#[derive(Clone, Copy)]
pub(super) struct Literal<'a> {
    pub text: &'a str,
    pub start: Option<usize>,
}

impl<'a> Literal<'a> {
    pub fn implicit(text: &'a str) -> Self {
        Self { text, start: None }
    }
    fn at(parent: &'a Annotation, raw: &'a str) -> Option<Self> {
        let text = raw.strip_prefix('"')?.strip_suffix('"')?;
        if text.is_empty() || text.len() > 2048 || text.contains(['\\', '"', '\r', '\n']) {
            return None;
        }
        let arg_start = (parent.at.end as usize).checked_sub(parent.args.len() + 1)?;
        let start = arg_start + parent.args.substr_range(text)?.start;
        Some(Self {
            text,
            start: Some(start),
        })
    }
}

pub(super) struct Rule<'a> {
    pub target: Literal<'a>,
    pub source: Option<Literal<'a>>,
    pub kind: &'static str,
}

fn read<'a>(parent: &'a Annotation, raw: &'a str) -> Option<Rule<'a>> {
    let mut target = None;
    let mut source = None;
    let mut kind = "explicit";
    for entry in split(raw, ',') {
        let (name, value) = entry.split_once('=')?;
        match name.trim() {
            "target" => target = Literal::at(parent, value.trim()),
            "source" => source = Some(Literal::at(parent, value.trim())?),
            "ignore" if value.trim() == "true" => kind = "ignore",
            "constant" => kind = "constant",
            "expression" => kind = "expression",
            _ => {}
        }
    }
    let target = target?;
    if source.is_none() && kind == "explicit" {
        source = Some(Literal::implicit(target.text));
    }
    Some(Rule {
        target,
        source,
        kind,
    })
}

pub(super) fn mappings<'a>(u: &Unit, s: &'a Symbol) -> (Vec<Rule<'a>>, bool, bool) {
    let mut rules = vec![];
    let mut partial = false;
    let mut by_default = true;
    for a in &s.annotations {
        if is(u, &a.name, "Mapping") {
            if let Some(rule) = read(a, &a.args) {
                rules.push(rule);
            } else {
                partial = true;
            }
        } else if is(u, &a.name, "Mappings") {
            for entry in entries(a, &["value"]) {
                if let Some((path, args)) = entry
                    .strip_prefix('@')
                    .and_then(|s| s.strip_suffix(')'))
                    .and_then(|s| s.split_once('('))
                    && is(u, path.trim(), "Mapping")
                    && let Some(rule) = read(a, args)
                {
                    rules.push(rule);
                } else {
                    partial = true;
                }
            }
        } else if is(u, &a.name, "BeanMapping")
            && arguments(a).any(|(k, v)| k == "ignoreByDefault" && v == "true")
        {
            by_default = false;
        } else if is(u, &a.name, "InheritConfiguration")
            || is(u, &a.name, "InheritInverseConfiguration")
        {
            partial = true;
        }
    }
    (rules, by_default && !partial, partial)
}
