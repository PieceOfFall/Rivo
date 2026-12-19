//! Mirrors IDEA's `StaticInitializerReferencesSubClassInspection`: flags
//! `static` field initializers or `static { ... }` blocks of a non-interface class
//! that instantiate or reference a subclass, risking JVM class-loading deadlock.
use super::warn;
use crate::{Collector, flow::children};
use anyhow::Result;
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::Kind;
use tree_sitter::Node;

pub(super) const RULE: &str = "StaticInitializerReferencesSubClass";

pub(super) fn check_static_scope(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    // Only check `static` fields or `static_initializer` blocks.
    if node.kind() == "field_declaration" {
        let is_static = node
            .named_child(0)
            .filter(|n| n.kind() == "modifiers")
            .is_some_and(|m| {
                text[m.byte_range()]
                    .split_whitespace()
                    .any(|w| w == "static")
            });
        if !is_static {
            return Ok(());
        }
    }
    let Some(base_id) = enclosing_class(r, file, node) else {
        return Ok(());
    };
    let base_sym = r.db.symbol(base_id);
    if base_sym.kind != Kind::Class {
        return Ok(());
    }
    let base_fqn = r.db.fqn(base_id);
    let base_simple = base_sym.name.clone();

    let mut stack: Vec<Node<'_>> = Vec::new();
    if node.kind() == "field_declaration" {
        for ch in children(node) {
            if ch.kind() == "variable_declarator"
                && let Some(val) = ch.child_by_field_name("value")
            {
                stack.push(val);
            }
        }
    } else {
        stack.push(node);
    }

    // Walk in source order and report at most one problem per static field / initializer
    // (matching `StaticInitializerReferencesSubClassInspection.findSubClassReference`).
    let mut found: Option<(usize, String)> = None;
    while let Some(cur) = stack.pop() {
        match cur.kind() {
            "method_declaration"
            | "constructor_declaration"
            | "type_arguments"
            | "lambda_expression"
            | "class_body"
            | "interface_body"
            | "enum_body" => continue,
            "object_creation_expression" => {
                if let Some(ty_node) = cur.child_by_field_name("type")
                    && let Some(sub_id) = resolve_subclass(r, file, ty_node, &base_fqn)
                    && !has_single_initialization_place(r, sub_id, base_id)
                {
                    let name_offset = rightmost_type_ident_offset(ty_node);
                    let sub_simple = r.db.symbol(sub_id).name.clone();
                    found = Some((name_offset, sub_simple));
                }
            }
            "field_access" | "method_invocation" => {
                if let Some(obj) = cur.child_by_field_name("object")
                    && matches!(obj.kind(), "identifier" | "field_access")
                    && let Some(sub_id) = resolve_subclass(r, file, obj, &base_fqn)
                    && !has_single_initialization_place(r, sub_id, base_id)
                {
                    let name_offset = rightmost_type_ident_offset(obj);
                    let sub_simple = r.db.symbol(sub_id).name.clone();
                    found = Some((name_offset, sub_simple));
                }
            }
            _ => {}
        }
        let mut kids: Vec<_> = children(cur).collect();
        kids.reverse();
        stack.extend(kids);
    }

    if let Some((offset, sub_simple)) = found {
        warn(
            report,
            node,
            text,
            offset,
            RULE,
            format!(
                "Referencing subclass {sub_simple} from superclass {base_simple} initializer might lead to class loading deadlock"
            ),
        )?;
    }
    Ok(())
}

fn enclosing_class(r: &Resolver<'_>, file: u32, node: Node<'_>) -> Option<SymbolId> {
    let mut cur = node.parent();
    while let Some(anc) = cur {
        if anc.kind() == "class_declaration" {
            let name = anc.child_by_field_name("name")?;
            let start = name.start_byte() as u32;
            let unit = r.db.unit(file);
            for (local, s) in unit.symbols.iter().enumerate() {
                if s.kind == Kind::Class && s.at.start == start {
                    return Some(SymbolId {
                        file,
                        local: local as u32,
                    });
                }
            }
            return None;
        }
        if matches!(
            anc.kind(),
            "interface_declaration" | "enum_declaration" | "record_declaration"
        ) {
            return None;
        }
        cur = anc.parent();
    }
    None
}

fn rightmost_type_ident_offset(node: Node<'_>) -> usize {
    match node.kind() {
        "generic_type" => node
            .named_child(0)
            .map(rightmost_type_ident_offset)
            .unwrap_or_else(|| node.start_byte()),
        "scoped_type_identifier" => node
            .named_children(&mut node.walk())
            .last()
            .map(|n| n.start_byte())
            .unwrap_or_else(|| node.start_byte()),
        "field_access" => node
            .child_by_field_name("field")
            .map(|n| n.start_byte())
            .unwrap_or_else(|| node.start_byte()),
        _ => node.start_byte(),
    }
}

fn resolve_subclass(
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    base_fqn: &str,
) -> Option<SymbolId> {
    let offset = rightmost_type_ident_offset(node) as u32;
    let site = r.db.reference_at(file, offset)?;
    let def = r.definition(site)?;
    let sym = r.db.symbol(def.symbol);
    let target = if sym.kind == Kind::Constructor {
        r.db.owner_type(def.symbol)?
    } else if sym.kind == Kind::Class {
        def.symbol
    } else {
        return None;
    };
    let target_fqn = r.db.fqn(target);
    if target_fqn == base_fqn {
        return None;
    }
    if r.assignable_types(&target_fqn)
        .iter()
        .any(|t| t == base_fqn)
    {
        Some(target)
    } else {
        None
    }
}

/// Mirrors `StaticInitializerReferencesSubClassInspection.hasSingleInitializationPlace`:
/// a `private` direct subclass referenced only once in its containing file cannot deadlock.
fn has_single_initialization_place(r: &mut Resolver<'_>, target: SymbolId, base: SymbolId) -> bool {
    let target_sym = r.db.symbol(target);
    if !target_sym.has_flag("private") {
        return false;
    }
    let base_sym = r.db.symbol(base);
    let direct_child = target_sym.parents.iter().any(|p| {
        let fqn = r.type_name(target, p);
        fqn == r.db.fqn(base) || p == &base_sym.name
    });
    if !direct_child && !base_sym.has_flag("private") {
        return false;
    }
    let refs = r.db.references_named(&target_sym.name);
    let mut count = 0usize;
    for &site in refs {
        if site.file != target.file {
            continue;
        }
        if let Some(d) = r.definition(site) {
            let is_target = d.symbol == target
                || (r.db.symbol(d.symbol).kind == Kind::Constructor
                    && r.db.owner_type(d.symbol) == Some(target));
            if is_target {
                count += 1;
                if count >= 2 {
                    return false;
                }
            }
        }
    }
    true
}
