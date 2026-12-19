//! The four inspections have separate applicability, anchors and suppressions.
use super::{
    FINAL_METHOD_IN_FINAL, FINAL_PRIVATE_METHOD, FINAL_STATIC_METHOD, PROTECTED_IN_FINAL,
    modifier_nodes, warn,
};
use crate::{Collector, Severity, suppression};
use anyhow::Result;
use rivo_java::{Resolver, SymbolId};
use tree_sitter::Node;

pub(super) fn owner(node: Node<'_>) -> Option<Node<'_>> {
    let mut body = node.parent()?;
    if body.kind() == "enum_body_declarations" {
        body = body.parent()?;
    }
    body.parent()
}

fn has(mods: &[Node<'_>], name: &str) -> bool {
    mods.iter().any(|m| m.kind() == name)
}

fn is_final(class: Node<'_>, mods: &[Node<'_>]) -> bool {
    match class.kind() {
        "class_declaration" => has(mods, "final") || (has(mods, "value") && !has(mods, "abstract")),
        "record_declaration" => true,
        "enum_declaration" => class.child_by_field_name("body").is_some_and(|body| {
            let mut cursor = body.walk();
            !body
                .named_children(&mut cursor)
                .any(|ch| ch.kind() == "enum_constant" && ch.child_by_field_name("body").is_some())
        }),
        _ => false,
    }
}

pub(super) fn declaration(r: &Resolver<'_>, file: u32, node: Node<'_>) -> Option<SymbolId> {
    let name = node.child_by_field_name("name")?;
    Some(r.db.target(file, name.start_byte() as u32).ok()?.symbol)
}

pub(super) fn safe_varargs(r: &Resolver<'_>, file: u32, node: Node<'_>, text: &str) -> bool {
    if !super::has_annotation_named(node, text, "SafeVarargs") {
        return false;
    }
    let Some(id) = declaration(r, file, node) else {
        return false;
    };
    let Some(annotation) = r.db.symbol(id).annotated("SafeVarargs") else {
        return false;
    };
    matches!(
        r.type_name(id, &annotation.name).as_str(),
        "java.lang.SafeVarargs" | "SafeVarargs"
    )
}

pub(in crate::style) fn protected(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
    classpath: &rivo_classpath::CheckClasspath,
) -> Result<()> {
    let mut cursor = node.walk();
    let Some(token) = node
        .children(&mut cursor)
        .find(|ch| ch.kind() == "protected")
    else {
        return Ok(());
    };
    let Some(node) = node.parent().filter(|n| {
        matches!(
            n.kind(),
            "method_declaration" | "constructor_declaration" | "field_declaration"
        )
    }) else {
        return Ok(());
    };
    let Some(class) = owner(node) else {
        return Ok(());
    };
    let mods = modifier_nodes(class);
    if !is_final(class, &mods)
        || has(&mods, "protected")
        || suppression::java(node, text, token.start_byte(), PROTECTED_IN_FINAL)
        || !report
            .profile
            .level(PROTECTED_IN_FINAL, Severity::Warning)
            .is_some_and(|s| s >= report.minimum)
    {
        return Ok(());
    }
    let Some(owner) = declaration(r, file, class) else {
        return Ok(());
    };
    let Some(hierarchy) = classpath.member_hierarchy(report.project, r, owner, report.budget)?
    else {
        return Ok(());
    };
    if node.kind() == "method_declaration"
        && declaration(r, file, node).is_none_or(|method| hierarchy.has_super_signature(r, method))
    {
        return Ok(());
    }
    let at = report.lines.position(token.start_byte())?;
    let mut emit = |subject: Node<'_>| {
        report.add_from(
            at,
            at,
            Severity::Warning,
            Some(PROTECTED_IN_FINAL),
            "Class member declared 'protected' in 'final' class".to_owned(),
            Some(subject.start_byte()),
        );
    };
    if node.kind() == "field_declaration" {
        let mut cursor = node.walk();
        for field in node.children_by_field_name("declarator", &mut cursor) {
            emit(field);
        }
    } else {
        emit(node);
    }
    Ok(())
}

// JavaPsiModifierUtil's incompatible pairs for methods with an explicit final.
fn legal(mods: &[Node<'_>]) -> bool {
    !has(mods, "abstract")
        && !(has(mods, "default") && (has(mods, "private") || has(mods, "static")))
        && !(has(mods, "native") && has(mods, "strictfp"))
        && ["public", "protected", "private"]
            .into_iter()
            .filter(|k| has(mods, k))
            .count()
            <= 1
}

pub(super) fn method(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
    mods: &[Node<'_>],
    level: Option<u16>,
) -> Result<()> {
    if node.kind() != "method_declaration" {
        return Ok(());
    }
    let Some(token) = mods.iter().find(|m| m.kind() == "final") else {
        return Ok(());
    };
    let is_static = has(mods, "static");
    let safe = safe_varargs(r, file, node, text);
    if legal(mods) {
        if is_static {
            warn(
                report,
                node,
                text,
                token.start_byte(),
                FINAL_STATIC_METHOD,
                "'static' method declared 'final'".into(),
            )?;
        }
        if has(mods, "private") && (!safe || level.is_none_or(|v| v >= 9)) {
            warn(
                report,
                node,
                text,
                token.start_byte(),
                FINAL_PRIVATE_METHOD,
                "'private' method declared 'final'".into(),
            )?;
        }
    }
    if (is_static || !safe)
        && let Some(class) = owner(node)
        && class.kind() != "enum_declaration"
        && is_final(class, &modifier_nodes(class))
    {
        for token in mods.iter().filter(|m| m.kind() == "final") {
            warn(
                report,
                node,
                text,
                token.start_byte(),
                FINAL_METHOD_IN_FINAL,
                "Method declared 'final' in 'final' class".into(),
            )?;
        }
    }
    Ok(())
}
