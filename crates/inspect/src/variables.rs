//! LocalRefUseInfo distinguishes the declaration a reference resolves to
//! from its spelling. Use the same file postings and resolver for variables
//! in conditions and for fields in the containing class.
use crate::{Collector, Severity, source::position};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{RefId, Resolver, SymbolId};
use rivo_syntax::UseKind;
use tree_sitter::Node;

pub(super) fn references(
    r: &mut Resolver<'_>,
    id: SymbolId,
    budget: &Budget,
) -> Result<Vec<RefId>> {
    let db = r.db;
    let sites = db.file_references_named(id.file, &db.symbol(id).name);
    let mut found = Vec::new();
    for (i, &site) in sites.iter().enumerate() {
        if i.is_multiple_of(128) {
            budget.check()?;
        }
        if db.reference(site).kind == UseKind::Value && r.definition(site) == Some(id.into()) {
            found.push(site);
        }
    }
    Ok(found)
}

fn in_static_initializer(mut place: Node<'_>) -> bool {
    while let Some(parent) = place.parent() {
        match parent.kind() {
            "static_initializer" => return true,
            "class_body" | "enum_body" | "interface_body" => break,
            _ => place = parent,
        }
    }
    false
}

pub(super) fn pattern(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    id: SymbolId,
    root: Node<'_>,
    text: &str,
) -> Result<()> {
    let symbol = r.db.symbol(id);
    let name = &symbol.name;
    let at = position(symbol.at);
    let static_block =
        crate::declarations::declaration(root, symbol).is_some_and(in_static_initializer);
    if let Some(context) = r.hidden_field_context(id, static_block)
        && !crate::suppression::java(
            root,
            text,
            symbol.at.start as usize,
            "PatternVariableHidesField",
        )
    {
        let class = &r.db.symbol(context).name;
        report.add(
            at,
            Severity::Warning,
            Some("PatternVariableHidesField"),
            format!("Pattern variable '{name}' hides field in class '{class}'"),
        );
    }
    // PsiUtil.isIgnoredName matches "ignored?[A-Za-z0-9]*".
    if !name
        .strip_prefix("ignore")
        .is_some_and(|tail| tail.bytes().all(|b| b.is_ascii_alphanumeric()))
        && !crate::suppression::java(root, text, symbol.at.start as usize, "unused")
        && references(r, id, report.budget)?.is_empty()
    {
        report.add(
            at,
            Severity::Warning,
            Some("unused"),
            format!("Pattern variable '{name}' is never used"),
        );
    }
    Ok(())
}
