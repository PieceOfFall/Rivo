//! Mirrors IDEA's `ClassEscapesItsScopeInspection` (`ClassEscapesDefinedScope`):
//! flags a `public` or `protected` field/method whose declared type exposes a
//! less-visible (package-private or `private`) class or interface.
use super::warn;
use crate::Collector;
use anyhow::Result;
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::Kind;
use tree_sitter::Node;

pub(super) const RULE: &str = "ClassEscapesDefinedScope";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Visibility {
    Private,
    PackageLocal,
    Protected,
    Public,
}

fn symbol_visibility(sym: &rivo_syntax::Symbol) -> Visibility {
    if sym.has_flag("public") {
        Visibility::Public
    } else if sym.has_flag("protected") {
        Visibility::Protected
    } else if sym.has_flag("private") {
        Visibility::Private
    } else {
        Visibility::PackageLocal
    }
}

fn effective_type_visibility(r: &Resolver<'_>, mut id: SymbolId) -> Visibility {
    let mut min_vis = Visibility::Public;
    loop {
        let sym = r.db.symbol(id);
        let mut vis = symbol_visibility(sym);
        if let Some(owner) = r.db.owner_type(id) {
            if r.db.symbol(owner).kind == Kind::Interface {
                vis = Visibility::Public;
            }
            min_vis = min_vis.min(vis);
            id = owner;
        } else {
            min_vis = min_vis.min(vis);
            break;
        }
    }
    min_vis
}

pub(super) fn check_member(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    file: u32,
    node: Node<'_>,
    kind: &str,
    text: &str,
) -> Result<()> {
    // Only check `public` or `protected` members (IDEA's default `checkPublicApi = true`).
    let member_vis = member_visibility(node, text);
    if member_vis < Visibility::Protected {
        return Ok(());
    }
    // Skip if enclosing class itself is not `public`/`protected`.
    if let Some(owner_vis) = enclosing_class_visibility(node, text)
        && owner_vis < Visibility::Protected
    {
        return Ok(());
    }
    let mut type_roots = Vec::new();
    match kind {
        "method_declaration" => {
            if let Some(ret) = node.child_by_field_name("type") {
                type_roots.push(ret);
            }
            if let Some(params) = node.child_by_field_name("parameters") {
                let mut pc = params.walk();
                for ch in params.named_children(&mut pc) {
                    if ch.kind() == "formal_parameter"
                        && let Some(ty) = ch.child_by_field_name("type")
                    {
                        type_roots.push(ty);
                    }
                }
            }
        }
        "constructor_declaration" => {
            if let Some(params) = node.child_by_field_name("parameters") {
                let mut pc = params.walk();
                for ch in params.named_children(&mut pc) {
                    if ch.kind() == "formal_parameter"
                        && let Some(ty) = ch.child_by_field_name("type")
                    {
                        type_roots.push(ty);
                    }
                }
            }
        }
        "field_declaration" => {
            if let Some(ty) = node.child_by_field_name("type") {
                type_roots.push(ty);
            }
        }
        _ => return Ok(()),
    }
    let unit = r.db.unit(file);
    for root in type_roots {
        check_type_tree(report, r, unit, member_vis, node, root, text)?;
    }
    Ok(())
}

fn check_type_tree(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    unit: &rivo_syntax::Unit,
    member_vis: Visibility,
    member_node: Node<'_>,
    root: Node<'_>,
    text: &str,
) -> Result<()> {
    let mut stack = vec![root];
    while let Some(cur) = stack.pop() {
        if matches!(cur.kind(), "type_identifier" | "scoped_type_identifier")
            && cur
                .parent()
                .is_none_or(|p| p.kind() != "scoped_type_identifier")
        {
            let raw = text[cur.byte_range()].trim();
            if let Some(sym_id) = resolve_project_type(r, unit, raw) {
                let target_vis = effective_type_visibility(r, sym_id);
                if target_vis < member_vis {
                    let simple = r.db.symbol(sym_id).name.as_str();
                    warn(
                        report,
                        member_node,
                        text,
                        cur.start_byte(),
                        RULE,
                        format!("Class '{simple}' is exposed outside its defined visibility scope"),
                    )?;
                }
            }
            continue;
        }
        let mut cursor = cur.walk();
        for ch in cur.named_children(&mut cursor) {
            stack.push(ch);
        }
    }
    Ok(())
}

fn resolve_project_type(r: &Resolver<'_>, unit: &rivo_syntax::Unit, raw: &str) -> Option<SymbolId> {
    if !raw.contains('.') {
        // Same compilation unit or same package.
        if !unit.package.is_empty() {
            let fqn = format!("{}.{raw}", unit.package);
            if let Some(&id) = r.db.types_named(&fqn).first()
                && !r.db.path(id.file).ends_with(".class")
            {
                return Some(id);
            }
        }
        for imp in &unit.imports {
            if !imp.is_static
                && imp.path.rsplit('.').next() == Some(raw)
                && let Some(&id) = r.db.types_named(&imp.path).first()
                && !r.db.path(id.file).ends_with(".class")
            {
                return Some(id);
            }
        }
        // Nested class declared in the same compilation unit.
        for &id in r.db.named(raw) {
            if r.db.symbol(id).kind.is_type()
                && r.db.unit(id.file).package == unit.package
                && !r.db.path(id.file).ends_with(".class")
            {
                return Some(id);
            }
        }
    } else if let Some(&id) = r.db.types_named(raw).first()
        && !r.db.path(id.file).ends_with(".class")
    {
        return Some(id);
    }
    None
}

fn member_visibility(node: Node<'_>, text: &str) -> Visibility {
    let mut c = node.walk();
    if let Some(mods) = node
        .named_children(&mut c)
        .find(|n| n.kind() == "modifiers")
    {
        let mut mc = mods.walk();
        for ch in mods.children(&mut mc) {
            if !ch.is_named() {
                match &text[ch.byte_range()] {
                    "public" => return Visibility::Public,
                    "protected" => return Visibility::Protected,
                    "private" => return Visibility::Private,
                    _ => {}
                }
            }
        }
    }
    if node.parent().and_then(|p| p.parent()).is_some_and(|o| {
        matches!(
            o.kind(),
            "interface_declaration" | "annotation_type_declaration"
        )
    }) {
        return Visibility::Public;
    }
    Visibility::PackageLocal
}

fn enclosing_class_visibility(node: Node<'_>, text: &str) -> Option<Visibility> {
    let mut cur = node.parent();
    let mut min_vis = Visibility::Public;
    let mut found = false;
    while let Some(p) = cur {
        if matches!(
            p.kind(),
            "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
        ) {
            found = true;
            min_vis = min_vis.min(member_visibility(p, text));
        }
        cur = p.parent();
    }
    found.then_some(min_vis)
}
