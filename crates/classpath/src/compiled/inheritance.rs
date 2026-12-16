//! Discover documented direct platform overrides from the configured SDK.
//! Match the erased input list before using the description. Never read
//! sources from an arbitrary parent path obtained from a classfile.
use super::{Class, Index, Member};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::documentation::{code_link, description};
use rivo_java_se::generics;
use rivo_syntax::Kind;
use rivo_toolchain::jdk;

use crate::source_signature::{erase, matching};

pub(super) fn rows(
    class: &Class,
    m: &Member<'_>,
    index: &Index,
    budget: &Budget,
) -> Result<Vec<(String, String)>> {
    let s = &m.decl.symbol;
    if m.flags & (2 | 8) != 0 || s.kind != Kind::Method {
        return Ok(vec![]);
    }
    let actual: Vec<_> = s.params.iter().map(|p| erase(&p.ty)).collect();
    let mut rows = vec![];
    let mut specified = Vec::new();
    let mut overrides = Vec::new();
    let mut release = None;
    for raw in class.parents.iter().take(16) {
        budget.check()?;
        let fqn = raw.split('<').next().unwrap_or("");
        if !(fqn.starts_with("java.") || fqn.starts_with("javax."))
            || (fqn == "java.lang.Object"
                && !matches!(
                    s.name.as_str(),
                    "toString" | "equals" | "hashCode" | "finalize" | "clone"
                ))
        {
            continue;
        }
        let sdk =
            release.get_or_insert_with(|| jdk::java_home().and_then(|home| jdk::major(&home)));
        let Some(api) = generics::class(fqn, *sdk) else {
            continue;
        };
        if !api.methods(&s.name).any(|candidate| {
            !candidate.is_static
                && candidate.signature().is_some_and(|sig| {
                    sig.inputs.len() == actual.len()
                        && sig
                            .inputs
                            .iter()
                            .zip(&actual)
                            .all(|(p, arg)| erase(&p.to_string()) == *arg)
                })
        }) {
            continue;
        }
        let Some(source) = index.sources.read(fqn, budget)? else {
            continue;
        };
        let unit = source.unit.as_ref();
        let Some(origin) = unit.symbols.iter().find(|sym| {
            sym.kind == Kind::Method
                && sym.name == s.name
                && !sym.has_flag("static")
                && sym.owner.is_some_and(|id| unit.fqn(id as usize) == fqn)
                && sym.params.len() == actual.len()
                && sym
                    .params
                    .iter()
                    .zip(&actual)
                    .all(|(p, arg)| matching(unit, &p.ty, arg))
        }) else {
            continue;
        };
        let kind = if api.interface { "interface" } else { "class" };
        let name = fqn.rsplit('.').next().unwrap_or(fqn);
        let link = code_link(name, fqn);
        if rows.is_empty()
            && let Some(body) = description(&source.text, origin.extent.start as usize)
        {
            rows.push((format!("From {kind}"), format!("{link}\n{body}")));
        }
        let target = format!("{fqn}#{}({})", s.name, actual.join(","));
        let items = if api.interface {
            &mut specified
        } else {
            &mut overrides
        };
        items.push(format!("{} in {kind} {link}", code_link(&s.name, &target)));
    }
    for (label, items) in [("Specified by", specified), ("Overrides", overrides)] {
        if !items.is_empty() {
            rows.push((label.to_owned(), items.join("\n")));
        }
    }
    Ok(rows)
}
