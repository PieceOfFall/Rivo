//! `Convert2Diamond` (`ExplicitTypeCanBeDiamondInspection`): detect explicit
//! type arguments on `new Foo<T>(...)` that can be replaced with `<>`.
use super::warn;
use crate::Collector;
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

pub(super) const RULE: &str = "Convert2Diamond";

pub(super) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
    level: Option<u16>,
) -> Result<()> {
    if level.is_some_and(|v| v < 7) {
        return Ok(());
    }
    if level.is_none_or(|v| v < 9) && find_child_kind(node, "class_body").is_some() {
        return Ok(());
    }
    let Some(ty) = node.child_by_field_name("type") else {
        return Ok(());
    };
    if ty.kind() != "generic_type" {
        return Ok(());
    }
    let Some(type_args) = find_child_kind(ty, "type_arguments") else {
        return Ok(());
    };
    let raw_args = &text[type_args.byte_range()];
    let Some(inner) = raw_args
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .map(str::trim)
    else {
        return Ok(());
    };
    if inner.is_empty() || contains_annotation(type_args) {
        return Ok(());
    }
    if !r.can_collapse_diamond(file, node, text) {
        return Ok(());
    }
    let offset = type_args.start_byte() + 1;
    warn(
        report,
        node,
        text,
        offset,
        RULE,
        format!("Explicit type argument {inner} can be replaced with <>"),
    )
}

fn find_child_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).find(|c| c.kind() == kind)
}

fn contains_annotation(node: Node<'_>) -> bool {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if matches!(n.kind(), "annotation" | "marker_annotation") {
            return true;
        }
        let mut c = n.walk();
        for ch in n.named_children(&mut c) {
            stack.push(ch);
        }
    }
    false
}
