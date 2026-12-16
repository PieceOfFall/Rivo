//! Match a source attachment to an already resolved binary declaration.
//! Source roots are tied to that library, including arbitrary IDEA ZIP names.
use super::{Index, declarations};
use crate::source_signature;
use crate::{archive::Location, roots::Root};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{Snapshot, Source, SymbolId};
use rivo_syntax::{Lang, Unit};
use serde_json::Value;
use std::sync::Arc;

fn select(unit: &Unit, data: &Snapshot, id: SymbolId) -> Option<u32> {
    let target = data.symbol(id);
    let name = data.fqn(id);
    let mut options = unit.symbols.iter().enumerate().filter(|(i, s)| {
        s.name == target.name
            && (s.kind == target.kind || (s.kind.is_type() && target.kind.is_type()))
            && s.params.len() == target.params.len()
            && unit.fqn(*i) == name
            && s.params.iter().zip(&target.params).all(|(src, binary)| {
                source_signature::matching(unit, &src.ty, &source_signature::erase(&binary.ty))
            })
    });
    let (n, _) = options.next()?;
    options.next().is_none().then_some(n as u32)
}

pub(super) fn find(
    index: &Index,
    loc: &Location,
    roots: Vec<Root>,
    data: &Snapshot,
    id: SymbolId,
    project: &Project,
    budget: &Budget,
) -> Result<Option<Value>> {
    let Some(stem) = loc.entry.strip_suffix(".class") else {
        return Ok(None);
    };
    let entry = format!("{}.java", stem.split('$').next().unwrap_or(stem));
    let attached = if roots.is_empty() {
        None
    } else {
        Some(index.attachments(roots, budget)?)
    };
    let jars = attached.as_ref().into_iter().flat_map(|sources| {
        (0..sources.roots.len().min(32)).map(move |root| (sources.as_ref(), root))
    });
    let mut bytes = 0;
    for (set, root) in jars.chain([(&index.archives, loc.root)]) {
        budget.check()?;
        let result = set.optional(
            &Location {
                root,
                entry: entry.clone(),
            },
            budget,
        );
        let Ok(Some(raw)) = result else {
            budget.check()?;
            continue;
        };
        bytes += raw.len();
        if bytes > 2 << 20 {
            break;
        }
        let Ok(text) = std::str::from_utf8(&raw) else {
            continue;
        };
        let unit = rivo_syntax::parse(Lang::Java, text, budget)?;
        let Some(local) = select(&unit, data, id) else {
            continue;
        };
        let path = declarations::relative(project.root(), &set.roots[root].path);
        let source = Source {
            path: format!("{path}!/{entry}"),
            unit: Arc::new(unit),
            bytes: raw.len() as u64,
        };
        let db = Snapshot::for_navigation(vec![source], budget)?;
        return db
            .symbol_info_from(text, SymbolId { file: 0, local }.into(), 1)
            .map(Some);
    }
    Ok(None)
}
