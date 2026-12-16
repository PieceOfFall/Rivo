//! Bind uses to a single declaration. Only calls on the object itself
//! are trusted. Passing a reference to arbitrary code is an escape.
use super::{
    access::{Action, Usage},
    balance, flow, origin,
};
use crate::{Collector, source::unparen};
use anyhow::Result;
use rivo_java::{RefId, Resolver};
use rivo_syntax::Kind;
use tree_sitter::Node;

fn collect<'a>(
    r: &mut Resolver<'_>,
    file: u32,
    block: Node<'a>,
    name: Node<'a>,
    aliases: &mut Vec<Node<'a>>,
    result: &mut Vec<Usage<'a>>,
) -> Option<()> {
    let db = r.db;
    let decl = db.target(file, name.start_byte() as u32).ok()?;
    let local = db.symbol(decl.symbol);
    if decl.parameter.is_some() || local.kind != Kind::Local {
        return None;
    }
    let refs = &db.unit(file).refs;
    let start = refs.partition_point(|e| e.at.start < local.at.end);
    let end = refs.partition_point(|e| e.at.start < local.extent.end);
    if end.saturating_sub(start) > 1024 {
        return None;
    }
    for (index, reference) in refs.get(start..end)?.iter().enumerate() {
        if reference.name.as_str() != local.name {
            continue;
        }
        let id = RefId {
            file,
            local: (start + index) as u32,
        };
        if r.definition(id)? != decl {
            continue;
        }
        if result.len() >= 128 {
            return None;
        }
        let at = reference.at;
        let object = block.descendant_for_byte_range(at.start as usize, at.end as usize)?;
        // The alias has a distinct binding. Include its references in the
        // same timeline only when the declaration itself binds it to us.
        if let Some(var) = object.parent()
            && var.kind() == "variable_declarator"
            && var.child_by_field_name("value") == Some(object)
            && var.parent()?.kind() == "local_variable_declaration"
        {
            aliases.push(var.child_by_field_name("name")?);
            continue;
        }
        result.push(Usage::bind(r, file, object));
    }
    Some(())
}

fn usages<'a>(
    r: &mut Resolver<'_>,
    file: u32,
    block: Node<'a>,
    name: Node<'a>,
) -> Option<Vec<Usage<'a>>> {
    let mut result = Vec::<Usage<'a>>::new();
    let mut aliases = vec![name];
    for i in 0..8 {
        let Some(&next) = aliases.get(i) else {
            // An assignment only detaches one name from the old object.
            // Don't transfer facts about that assignment to another alias.
            if aliases.len() > 1 {
                for usage in &mut result {
                    if matches!(usage.action, Action::Replace) {
                        usage.action = Action::Escape;
                    }
                }
            }
            result.sort_by_key(|u: &Usage<'_>| u.object.start_byte());
            return Some(result);
        };
        collect(r, file, block, next, &mut aliases, &mut result)?;
    }
    None
}

pub(crate) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    declaration: Node<'_>,
    text: &str,
) -> Result<()> {
    let (Some(name), Some(value), Some(block)) = (
        declaration.child_by_field_name("name"),
        declaration.child_by_field_name("value").map(unparen),
        declaration.parent().and_then(|stmt| stmt.parent()),
    ) else {
        return Ok(());
    };
    if !matches!(block.kind(), "block" | "constructor_body")
        || value.byte_range().len() > 1024
        || !matches!(
            value.kind(),
            "object_creation_expression" | "method_invocation"
        )
    {
        return Ok(());
    }
    if let Some(origin) = origin::resolve(r, file, value)
        && let Some(uses) = usages(r, file, block, name)
        && !uses.is_empty()
    {
        for u in &uses {
            if u.view
                && u.name(text) == Some("clear")
                && let Some(method) = u.object.child_by_field_name("name")
                && !crate::suppression::java(u.object, text, method.start_byte(), super::REDUNDANT)
            {
                report.add(
                    report.lines.position(method.start_byte())?,
                    crate::Severity::Warning,
                    Some(super::REDUNDANT),
                    format!("Redundant '{}()' call", &text[method.byte_range()]),
                );
            }
        }
        flow::check(report, text, origin, block, &uses)?;
        balance::check(report, text, origin, name, &uses)?;
    }
    Ok(())
}
