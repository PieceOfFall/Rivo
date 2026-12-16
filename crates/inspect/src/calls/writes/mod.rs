//! A fresh receiver must not escape, and every intermediate call must
//! both update that receiver and return it. Ordinary calls on aliases are
//! handled separately from direct creation expressions.
pub(super) mod local;
mod source;

use crate::{
    Collector, Severity, containers::Family, flow::children, source::unparen, suppression,
};
use anyhow::Result;
use rivo_java::{ApiMethod, Resolver};
use tree_sitter::Node;

pub(super) const RULE: &str = "WriteOnlyObject";

fn platform(api: &ApiMethod, chained: bool, release: Option<u16>) -> bool {
    let name = api.name.as_str();
    if api.is_static {
        return false;
    }
    match api.owner.as_str() {
        "java.lang.StringBuilder"
        | "java.lang.StringBuffer"
        | "java.lang.AbstractStringBuilder" => matches!(
            name,
            "append" | "appendCodePoint" | "reverse" | "delete" | "deleteCharAt" | "replace"
        ),
        _ if chained => false,
        "java.util.concurrent.atomic.AtomicBoolean" => name == "set",
        owner => match Family::platform(owner, release) {
            Some(Family::Collection) => matches!(
                name,
                "add"
                    | "addAll"
                    | "clear"
                    | "remove"
                    | "removeAll"
                    | "retainAll"
                    | "set"
                    | "sort"
                    | "replaceAll"
                    | "poll"
            ),
            Some(Family::Map) => matches!(
                name,
                "put"
                    | "putAll"
                    | "putIfAbsent"
                    | "clear"
                    | "remove"
                    | "replace"
                    | "replaceAll"
                    | "compute"
                    | "computeIfAbsent"
                    | "computeIfPresent"
                    | "merge"
            ),
            None => false,
        },
    }
}

/// Accept a simple double-brace initializer on a known container. An
/// override or an initializer that can expose the instance invalidates
/// the write-only argument, even when the final call looks like a write.
fn initializes_only(
    r: &mut Resolver<'_>,
    file: u32,
    object: Node<'_>,
    body: Node<'_>,
) -> Option<()> {
    if body.byte_range().len() > 2048 || body.has_error() {
        return None;
    }
    let id = crate::source::constructor(r.db, file, object.child_by_field_name("type")?)?;
    let owner = r.api_method(id, None)?.owner;
    let family = Family::platform(&owner, r.db.release(file))?;
    for block in children(body) {
        if block.kind() != "block" {
            return None;
        }
        for stmt in children(block) {
            let call = children(stmt).next()?;
            if stmt.kind() != "expression_statement"
                || call.kind() != "method_invocation"
                || call.child_by_field_name("object").is_some()
            {
                return None;
            }
            let name = call.child_by_field_name("name")?;
            let site = r.db.reference_at(file, name.start_byte() as u32)?;
            let member = r.db.reference(site);
            if !matches!(
                (family, member.name.as_str(), member.args.len()),
                (Family::Collection, "add", 1) | (Family::Map, "put", 2)
            ) || children(call.child_by_field_name("arguments")?).any(|n| {
                !(n.kind().ends_with("_literal")
                    || matches!(n.kind(), "identifier" | "true" | "false"))
            }) {
                return None;
            }
        }
    }
    Some(())
}

fn mutation_chain<'t>(
    resolver: &mut Resolver<'_>,
    file: u32,
    mut call: Node<'t>,
) -> Option<Node<'t>> {
    let mut chain = Vec::new();
    let origin = loop {
        if chain.len() == 16 {
            return None;
        }
        let object = unparen(call.child_by_field_name("object")?);
        chain.push(call);
        match object.kind() {
            "method_invocation" => call = object,
            "object_creation_expression" => {
                if let Some(body) = children(object).find(|c| c.kind() == "class_body") {
                    initializes_only(resolver, file, object, body)?;
                }
                break object;
            }
            _ => return None,
        }
    };
    for (i, step) in chain.into_iter().enumerate() {
        let name = step.child_by_field_name("name")?;
        let id = resolver.db.reference_at(file, name.start_byte() as u32)?;
        if let Some(target) = resolver.definition(id) {
            source::mutates(resolver, target.symbol, i != 0)?;
        } else if !platform(
            &resolver.api_method(id, None)?,
            i != 0,
            resolver.db.release(file),
        ) {
            return None;
        }
    }
    Some(origin)
}

pub(super) fn check(
    report: &mut Collector<'_>,
    resolver: &mut Resolver<'_>,
    file: u32,
    call: Node<'_>,
    text: &str,
) -> Result<()> {
    if let Some(origin) = mutation_chain(resolver, file, call)
        && let Some(ty) = origin.child_by_field_name("type")
        && !suppression::java(call, text, ty.start_byte(), RULE)
    {
        report.add(
            report.lines.position(ty.start_byte())?,
            Severity::Warning,
            Some(RULE),
            "Write-only object".into(),
        );
    }
    Ok(())
}
