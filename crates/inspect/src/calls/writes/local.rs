//! A single declaration, an unaliased initializer and a bounded set of
//! write-only references in the declaring block are required for this check.
use super::{RULE, source};
use crate::{Collector, Severity, flow::children, suppression};
use anyhow::Result;
use rivo_java::{RefId, Resolver, SymbolId};
use rivo_syntax::{Kind, SimpleBody};
use tree_sitter::Node;

fn first_update(resolver: &mut Resolver<'_>, call: RefId) -> Option<SymbolId> {
    let db = resolver.db;
    let reference = db.reference(call);
    let matches = db.named(&reference.name);
    if matches.len() <= 32
        && !matches.iter().any(|id| {
            matches!(
                db.unit(id.file).simple_body(id.local),
                Some(SimpleBody::Updates { .. })
            )
        })
    {
        return None;
    }
    let method = resolver.definition(call)?.symbol;
    source::mutates(resolver, method, false)?;
    Some(method)
}

fn written_local<'t>(
    resolver: &mut Resolver<'_>,
    site: RefId,
    root: Node<'t>,
    receiver: Node<'_>,
) -> Option<Node<'t>> {
    let file = site.file;
    let method = first_update(resolver, site)?;
    let db = resolver.db;
    let id = db.reference_at(file, receiver.start_byte() as u32)?;
    let local = resolver.definition(id)?;
    let s = db.symbol(local.symbol);
    if local.parameter.is_some() || s.kind != Kind::Local || local.symbol.file != file {
        return None;
    }
    let name = root.descendant_for_byte_range(s.at.start as usize, s.at.end as usize)?;
    let declarator = name.parent()?;
    let value = declarator.child_by_field_name("value")?;
    let block = declarator.parent()?.parent()?;
    if value.kind() != "object_creation_expression"
        || children(value).any(|c| c.kind() == "class_body")
        || block.kind() != "block"
    {
        return None;
    }
    let refs = &db.unit(file).refs;
    let start = refs.partition_point(|r| r.at.start < s.at.end);
    let end = refs.partition_point(|r| r.at.start < s.extent.end);
    if end.saturating_sub(start) > 512 {
        return None;
    }
    let mut seen = false;
    for (i, reference) in refs.get(start..end)?.iter().enumerate() {
        if reference.name.as_str() != s.name {
            continue;
        }
        let use_id = RefId {
            file,
            local: (start + i) as u32,
        };
        if resolver.definition(use_id)? != local {
            continue;
        }
        // Only the first use publishes a diagnostic at the declaration.
        if !seen && use_id != id {
            return None;
        }
        seen = true;
        let at = reference.at;
        let use_node = root.descendant_for_byte_range(at.start as usize, at.end as usize)?;
        let call = use_node.parent()?;
        let stmt = call.parent()?;
        if call.kind() != "method_invocation"
            || call.child_by_field_name("object")? != use_node
            || stmt.kind() != "expression_statement"
            || stmt.parent()? != block
        {
            return None;
        }
        let token = call.child_by_field_name("name")?;
        let binding = db.reference_at(file, token.start_byte() as u32)?;
        if binding != site {
            let other = resolver.definition(binding)?.symbol;
            if db.owner_type(other)? != db.owner_type(method)? {
                return None;
            }
            source::mutates(resolver, other, false)?;
        }
    }
    seen.then_some(name)
}

pub(in crate::calls) fn check(
    report: &mut Collector<'_>,
    resolver: &mut Resolver<'_>,
    site: RefId,
    root: Node<'_>,
    receiver: Node<'_>,
    text: &str,
) -> Result<()> {
    if let Some(name) = written_local(resolver, site, root, receiver)
        && !suppression::java(name, text, name.start_byte(), RULE)
    {
        report.add(
            report.lines.position(name.start_byte())?,
            Severity::Warning,
            Some(RULE),
            "Write-only object".into(),
        );
    }
    Ok(())
}
