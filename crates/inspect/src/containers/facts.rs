//! Consequences of a proven empty receiver. An overload taking an
//! integer index has different failure semantics from remove(Object).
use super::{
    REDUNDANT,
    access::{Action, Usage},
    origin::{Origin, Seed},
    warn,
};
use crate::{Collector, Severity, suppression};
use anyhow::Result;
use tree_sitter::Node;

fn condition(mut call: Node<'_>) -> bool {
    while let Some(parent) = call.parent() {
        if parent.kind() != "parenthesized_expression" {
            return parent.child_by_field_name("condition") == Some(call);
        }
        call = parent;
    }
    false
}

fn constant(call: Node<'_>, method: &str, text: &str) -> Option<String> {
    if call.byte_range().len() > 1024 {
        return None;
    }
    let branch = condition(call);
    let value = match method {
        "contains" | "containsKey" | "containsValue" => "false",
        "size" => "0",
        "isEmpty" => "true",
        "peek" => "null",
        "add" if branch => "true",
        _ => return None,
    };
    let label = if branch { "Condition" } else { "Result of" };
    let expression = &text[call.byte_range()];
    Some(format!("{label} '{expression}' is always '{value}'"))
}

pub(super) fn empty(
    report: &mut Collector<'_>,
    text: &str,
    origin: Origin,
    usage: Usage<'_>,
) -> Result<()> {
    let object = usage.object;
    let call = usage.call().unwrap_or(object);
    if usage.redundant(origin.family, text) {
        warn(report, text, usage.family(origin.family), object, call)?;
    }
    let Action::Method {
        name,
        used,
        indexed,
        ..
    } = usage.action
    else {
        return Ok(());
    };
    let method = &text[name.byte_range()];
    let mut issue = |rule, anchor: Node<'_>, message| -> Result<()> {
        if !suppression::java(call, text, anchor.start_byte(), rule) {
            report.add(
                report.lines.position(anchor.start_byte())?,
                Severity::Warning,
                Some(rule),
                message,
            );
        }
        Ok(())
    };
    if indexed {
        issue(
            "DataFlowIssue",
            name,
            format!("The call to '{method}' always fails as an argument is out of bounds"),
        )?;
    } else if origin.seed == Seed::Immutable
        && matches!(
            method,
            "add"
                | "addAll"
                | "set"
                | "put"
                | "putAll"
                | "putIfAbsent"
                | "clear"
                | "remove"
                | "removeAll"
                | "removeIf"
                | "retainAll"
                | "replace"
                | "replaceAll"
                | "sort"
        )
    {
        issue("DataFlowIssue", name, "Immutable object is modified".into())?;
    } else if used && let Some(message) = constant(call, method, text) {
        issue("ConstantValue", call, message)?;
    }
    if method == "iterator" && object.kind() == "object_creation_expression" {
        issue(
            REDUNDANT,
            name,
            "'iterator' can be replaced with 'Collections.emptyIterator()'".into(),
        )?;
    }
    Ok(())
}
