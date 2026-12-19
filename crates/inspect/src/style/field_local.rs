//! FieldCanBeLocalInspection, with the default single-executable setting.
//! Resolve references before classifying the access or its enclosing block.
use super::warn;
use crate::{
    Collector,
    flow::{
        children,
        fields::{self, Access},
    },
    variables,
};
use anyhow::Result;
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::{Kind, Lang, expression, java_primitive};
use std::collections::BTreeMap;
use tree_sitter::Node;

pub(super) const RULE: &str = "FieldCanBeLocal";

struct Candidate<'t> {
    name: Node<'t>,
    body: Node<'t>,
    accesses: Vec<Access>,
}

pub(super) fn check_class(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    class: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(body) = class.child_by_field_name("body") else {
        return Ok(());
    };
    let db = r.db;
    let mut selected = Vec::new();
    let mut pending = BTreeMap::<_, Vec<Candidate<'_>>>::new();
    for field in children(body).filter(|n| n.kind() == "field_declaration") {
        report.budget.check()?;
        for decl in children(field).filter(|n| n.kind() == "variable_declarator") {
            let Some(name) = decl.child_by_field_name("name") else {
                continue;
            };
            let Ok(target) = db.target(file, name.start_byte() as u32) else {
                continue;
            };
            let id = target.symbol;
            let s = db.symbol(id);
            if s.kind != Kind::Field
                || !s.has_flag("private")
                || s.has_flag("volatile")
                || !s.annotations.is_empty()
                || (s.has_flag("static") && s.has_flag("final"))
            {
                continue;
            }
            let Some(candidate) = candidate(report, r, id, class, name)? else {
                continue;
            };
            let initial = decl.child_by_field_name("value");
            let written = candidate
                .accesses
                .iter()
                .any(|a| matches!(a, Access::Assign(_)));
            let constructor = candidate.body.kind() == "constructor_body"
                && !s.has_flag("static")
                && initial.is_some()
                && body.byte_range().contains(&candidate.body.start_byte());
            if constructor || (!written && initial.is_some_and(|n| constant(r, id, n, text))) {
                selected.push(name);
            } else if written {
                pending
                    .entry(candidate.body.start_byte())
                    .or_default()
                    .push(candidate);
            }
        }
    }
    // A read-only constant needs no flow walk. Analyze the remaining
    // writes together, without scanning the full class for every field.
    for candidates in pending.into_values() {
        for group in candidates.chunks(fields::BATCH) {
            let eligible = fields::overwritten(
                group[0].body,
                text,
                report.budget,
                group.iter().map(|c| c.accesses.as_slice()),
            )?;
            for (i, c) in group.iter().enumerate() {
                if eligible & (1 << i) != 0 {
                    selected.push(c.name);
                }
            }
        }
    }
    selected.sort_unstable_by_key(Node::start_byte);
    for name in selected {
        warn(
            report,
            name,
            text,
            name.start_byte(),
            RULE,
            "Field can be converted to a local variable".into(),
        )?;
    }
    Ok(())
}

fn candidate<'t>(
    report: &Collector<'_>,
    r: &mut Resolver<'_>,
    id: SymbolId,
    class: Node<'t>,
    name: Node<'t>,
) -> Result<Option<Candidate<'t>>> {
    let db = r.db;
    let refs = variables::references(r, id, report.budget)?;
    if refs.is_empty() {
        return Ok(None);
    }
    let mut scope = None;
    let mut accesses = Vec::with_capacity(refs.len());
    for site in refs {
        let at = db.reference(site).at.range();
        let Some(node) = class.descendant_for_byte_range(at.start, at.end) else {
            return Ok(None);
        };
        let Some((body, access)) = access(node) else {
            return Ok(None);
        };
        if scope.replace(body).is_some_and(|previous| previous != body) {
            return Ok(None);
        }
        accesses.push(access);
    }
    for (i, reference) in db.unit(id.file).doc_references.iter().enumerate() {
        if i.is_multiple_of(256) {
            report.budget.check()?;
        }
        if reference.text.contains(db.symbol(id).name.as_str())
            && r.doc_references(id.file, reference, id, report.budget)?
        {
            return Ok(None);
        }
    }
    Ok(scope.map(|body| Candidate {
        name,
        body,
        accesses,
    }))
}

/// A write takes effect when the assignment completes. A bare reference
/// or a reference through unqualified this can become a local access.
fn access(mut node: Node<'_>) -> Option<(Node<'_>, Access)> {
    let mut parent = node.parent()?;
    if parent.kind() == "field_access" && parent.child_by_field_name("field") == Some(node) {
        if parent.child_by_field_name("object")?.kind() != "this" {
            return None;
        }
        node = parent;
        parent = node.parent()?;
    }
    let mut access = Access::Read(node.id());
    while parent.kind() == "parenthesized_expression" {
        node = parent;
        parent = node.parent()?;
    }
    if parent.kind() == "update_expression" {
        return None;
    }
    if parent.kind() == "assignment_expression" && parent.child_by_field_name("left") == Some(node)
    {
        if parent.child_by_field_name("operator")?.kind() != "=" {
            return None;
        }
        access = Access::Assign(parent.id());
    }
    loop {
        match parent.kind() {
            "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration" => {
                return Some((parent.child_by_field_name("body")?, access));
            }
            "block"
                if matches!(
                    parent.parent()?.kind(),
                    "class_body" | "static_initializer" | "enum_body"
                ) =>
            {
                return Some((parent, access));
            }
            "field_declaration"
            | "explicit_constructor_invocation"
            | "class_body"
            | "lambda_expression" => return None,
            _ => parent = parent.parent()?,
        }
    }
}

fn constant(r: &mut Resolver<'_>, id: SymbolId, node: Node<'_>, text: &str) -> bool {
    let ty = r.db.symbol(id).ty.trim();
    if !java_primitive(ty)
        && !matches!(
            r.java_type_text(id, ty).as_str(),
            "java.lang.String"
                | "java.lang.Boolean"
                | "java.lang.Byte"
                | "java.lang.Short"
                | "java.lang.Character"
                | "java.lang.Integer"
                | "java.lang.Long"
                | "java.lang.Float"
                | "java.lang.Double"
        )
    {
        return false;
    }
    let value = super::unparen(node);
    matches!(
        value.kind(),
        "string_literal"
            | "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "character_literal"
            | "true"
            | "false"
    ) || r
        .constant_int(id.file, &expression(Lang::Java, text, Some(value)))
        .is_some()
}
