use super::execution::Signature;
use crate::annotations::{arguments, literal, short, split};
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::{Annotation, Kind};

pub(super) fn expression(a: &Annotation) -> Option<String> {
    let (_, raw) = arguments(a).find(|(k, _)| matches!(*k, "pointcut" | "value"))?;
    let mut result = String::new();
    for segment in split(raw, '+') {
        result.push_str(&literal(segment)?);
    }
    (!result.is_empty() && result.len() <= 4096).then_some(result)
}

pub(super) enum Pointcut {
    All(Vec<Pointcut>),
    Any(Vec<Pointcut>),
    Not(Box<Pointcut>),
    Annotation { on_class: bool, name: String },
    Execution(Box<Signature>),
}

impl Pointcut {
    pub fn parse(r: &Resolver<'_>, id: SymbolId, expr: &str) -> Option<Self> {
        let mut remaining = 128;
        Self::build(r, id, expr, 0, &mut remaining)
    }

    fn build(
        r: &Resolver<'_>,
        id: SymbolId,
        expr: &str,
        depth: u32,
        remaining: &mut u32,
    ) -> Option<Self> {
        if depth > 16 || *remaining == 0 {
            return None;
        }
        *remaining -= 1;
        let raw = expr.trim();
        let next = depth + 1;
        for op in ['|', '&'] {
            let parts = split(raw, op).collect::<Vec<_>>();
            if parts.len() > 1 {
                let rules = parts
                    .into_iter()
                    .map(|v| Self::build(r, id, v, next, remaining))
                    .collect::<Option<Vec<_>>>()?;
                return Some(if op == '|' {
                    Self::Any(rules)
                } else {
                    Self::All(rules)
                });
            }
        }
        if let Some(rest) = raw.strip_prefix('!') {
            return Some(Self::Not(Box::new(Self::build(
                r, id, rest, next, remaining,
            )?)));
        }
        let (name, args) = raw.strip_suffix(')')?.split_once('(')?;
        let arg = args.trim();
        match name.trim() {
            "" => Self::build(r, id, arg, next, remaining),
            "execution" => Some(Self::Execution(Box::new(Signature::parse(arg)?))),
            "within" => Some(Self::Execution(Box::new(Signature::within(arg)?))),
            "@annotation" | "@within" => {
                let ty =
                    r.db.symbol(id)
                        .params
                        .iter()
                        .find(|p| p.name == arg)
                        .map_or(arg, |p| p.ty.as_str());
                let target = r.type_name(id, ty);
                if target.is_empty()
                    || !target
                        .chars()
                        .all(|c| c.is_alphanumeric() || "_.$".contains(c))
                {
                    return None;
                }
                Some(Self::Annotation {
                    on_class: name.trim() == "@within",
                    name: target,
                })
            }
            local if arg.is_empty() && !local.contains('.') => {
                let owner = r.db.owner_type(id)?;
                let mut candidates = r.db.named(local).iter().filter(|&&s| {
                    let sym = r.db.symbol(s);
                    sym.kind == Kind::Method
                        && sym.params.is_empty()
                        && r.db.owner_type(s) == Some(owner)
                        && sym.annotated("Pointcut").is_some()
                });
                let point = *candidates.next()?;
                if candidates.next().is_some() {
                    return None;
                }
                let sub = expression(r.db.symbol(point).annotated("Pointcut")?)?;
                Self::build(r, point, &sub, next, remaining)
            }
            _ => None,
        }
    }

    pub fn matches(&self, r: &Resolver<'_>, id: SymbolId, class: SymbolId) -> bool {
        match self {
            Self::All(parts) => parts.iter().all(|part| part.matches(r, id, class)),
            Self::Any(parts) => parts.iter().any(|part| part.matches(r, id, class)),
            Self::Not(part) => !part.matches(r, id, class),
            Self::Execution(pattern) => pattern.matches(r, id, class),
            Self::Annotation { on_class, name } => {
                let target = if *on_class { class } else { id };
                r.db.symbol(target).annotations.iter().any(|attr| {
                    let ty = r.type_name(target, &attr.name);
                    ty == *name || (!name.contains('.') && short(&ty) == name)
                })
            }
        }
    }
}
