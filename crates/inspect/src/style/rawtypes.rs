//! Mirrors IDEA's `RawUseOfParameterizedTypeInspection` (`rawtypes`): flags raw
//! references to generic classes/interfaces without type arguments.
use super::warn;
use crate::{Collector, suppression};
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

pub(super) const RULE: &str = "rawtypes";

pub(super) fn check(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
    level: Option<u16>,
) -> Result<()> {
    if level.is_some_and(|v| v < 5) {
        return Ok(());
    }
    let Some(parent) = node.parent() else {
        return Ok(());
    };
    // Skip if already parameterized (`generic_type` supplies `type_arguments`) or
    // part of a larger `scoped_type_identifier` (handled at the outer node).
    if matches!(
        parent.kind(),
        "generic_type" | "scoped_type_identifier" | "annotation" | "marker_annotation"
    ) {
        return Ok(());
    }
    if in_exempt_context(node) {
        return Ok(());
    }
    let raw_name = text[node.byte_range()].trim();
    if raw_name.is_empty() {
        return Ok(());
    }
    let unit = r.db.unit(file);
    let fqn = resolve_type_fqn(r, unit, node, text, raw_name);
    let is_parameterized = if let Some(&sym_id) = r.db.types_named(&fqn).first() {
        !r.db.symbol(sym_id).type_params.is_empty()
    } else {
        rivo_java_se::generics::class(&fqn, level).is_some_and(|cls| !cls.parameters.is_empty())
    };
    if !is_parameterized {
        return Ok(());
    }
    let offset = node.start_byte();
    if suppression::java(node, text, offset, "RawUseOfParameterized")
        || suppression::java(node, text, offset, "RawUseOfParameterizedType")
    {
        return Ok(());
    }
    let simple = raw_name.rsplit('.').next().unwrap_or(raw_name);
    warn(
        report,
        node,
        text,
        offset,
        RULE,
        format!("Raw use of parameterized class '{simple}'"),
    )
}

fn in_exempt_context(node: Node<'_>) -> bool {
    let mut cur = node;
    while let Some(parent) = cur.parent() {
        match parent.kind() {
            "class_literal"
            | "record_pattern"
            | "import_declaration"
            | "package_declaration"
            | "permits"
            | "type_parameter"
            | "annotation"
            | "marker_annotation" => return true,
            "instanceof_expression" => {
                // Non-pattern `x instanceof List` cannot be parameterized,
                // whereas Java 16+ pattern `x instanceof List list` CAN (`List<?> list`).
                return parent.child_by_field_name("name").is_none();
            }
            "array_creation_expression" => return true,
            "array_type" => {
                // `List[]::new` cannot be parameterized in Java.
                if parent
                    .parent()
                    .is_some_and(|gp| gp.kind() == "method_reference")
                {
                    return true;
                }
            }
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration" => {
                // Declaration name itself is never a raw use.
                if parent.child_by_field_name("name") == Some(cur) {
                    return true;
                }
                return false;
            }
            "block"
            | "class_body"
            | "interface_body"
            | "method_declaration"
            | "constructor_declaration"
            | "field_declaration"
            | "local_variable_declaration"
            | "formal_parameter"
            | "cast_expression"
            | "object_creation_expression"
            | "superclass"
            | "super_interfaces"
            | "extends_interfaces"
            | "type_arguments" => {
                return false;
            }
            _ => {}
        }
        cur = parent;
    }
    false
}

fn resolve_type_fqn(
    r: &Resolver<'_>,
    unit: &rivo_syntax::Unit,
    node: Node<'_>,
    text: &str,
    raw_name: &str,
) -> String {
    if raw_name.contains('.') {
        return raw_name.to_owned();
    }
    // JLS §6.5.5.1: enclosing type declarations' member types (and inherited member types)
    // shadow top-level declarations in the same package and imports.
    let mut enclosing_names = Vec::new();
    let mut cur = node.parent();
    while let Some(anc) = cur {
        if matches!(
            anc.kind(),
            "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "annotation_type_declaration"
        ) && let Some(name_node) = anc.child_by_field_name("name")
        {
            enclosing_names.push(&text[name_node.byte_range()]);
        }
        cur = anc.parent();
    }
    enclosing_names.reverse();
    for depth in (1..=enclosing_names.len()).rev() {
        let prefix = if unit.package.is_empty() {
            enclosing_names[..depth].join(".")
        } else {
            format!("{}.{}", unit.package, enclosing_names[..depth].join("."))
        };
        let member = format!("{prefix}.{raw_name}");
        if !r.db.types_named(&member).is_empty() {
            return member;
        }
        // Check supertypes of the enclosing class for inherited nested types.
        for sup in r.assignable_types(&prefix) {
            let inherited = format!("{sup}.{raw_name}");
            if !r.db.types_named(&inherited).is_empty() {
                return inherited;
            }
        }
    }
    for imp in &unit.imports {
        if !imp.is_static
            && imp
                .path
                .rsplit('.')
                .next()
                .is_some_and(|last| last == raw_name)
        {
            return imp.path.clone();
        }
    }
    if !unit.package.is_empty() {
        let same_pkg = format!("{}.{}", unit.package, raw_name);
        if !r.db.types_named(&same_pkg).is_empty() {
            return same_pkg;
        }
    }
    for imp in &unit.imports {
        if !imp.is_static
            && let Some(pkg) = imp.path.strip_suffix(".*")
        {
            let cand = format!("{pkg}.{raw_name}");
            if !r.db.types_named(&cand).is_empty()
                || rivo_java_se::generics::class(&cand, None).is_some()
            {
                return cand;
            }
        }
    }
    let java_lang = format!("java.lang.{raw_name}");
    if rivo_java_se::generics::class(&java_lang, None).is_some() {
        return java_lang;
    }
    raw_name.to_owned()
}
