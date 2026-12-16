//! A fresh receiver must not escape, and every intermediate call must
//! both update that receiver and return it. Ordinary calls on aliases are
//! handled separately from direct creation expressions.
pub(super) mod local;
mod source;

use crate::{Collector, Severity, flow::children, suppression};
use anyhow::Result;
use rivo_java::{ApiMethod, Resolver};
use tree_sitter::Node;

pub(super) const RULE: &str = "WriteOnlyObject";

fn platform(api: &ApiMethod, chained: bool) -> bool {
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
        "java.util.ArrayList"
        | "java.util.LinkedList"
        | "java.util.HashSet"
        | "java.util.LinkedHashSet"
        | "java.util.TreeSet"
        | "java.util.AbstractList"
        | "java.util.AbstractCollection"
        | "java.util.AbstractSet"
        | "java.util.List"
        | "java.util.Collection"
        | "java.util.Set" => matches!(
            name,
            "add" | "addAll" | "clear" | "remove" | "removeAll" | "retainAll" | "set" | "sort"
        ),
        "java.util.HashMap"
        | "java.util.LinkedHashMap"
        | "java.util.TreeMap"
        | "java.util.Map"
        | "java.util.AbstractMap" => matches!(
            name,
            "put" | "putAll" | "putIfAbsent" | "clear" | "remove" | "replace" | "compute"
        ),
        "java.util.concurrent.atomic.AtomicBoolean" => name == "set",
        _ => false,
    }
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
        let object = call.child_by_field_name("object")?;
        chain.push(call);
        match object.kind() {
            "method_invocation" => call = object,
            "object_creation_expression" if !children(object).any(|c| c.kind() == "class_body") => {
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
        } else if !platform(&resolver.api_method(id, None)?, i != 0) {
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
