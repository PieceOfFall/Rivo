//! Mirrors IDEA's `UnnecessaryBoxing` (`Integer.valueOf(x)` / `new Integer(x)`
//! in auto-boxing contexts) and `UnnecessaryUnboxing` (`x.longValue()` when the
//! result is immediately re-boxed or used in a primitive context).
use super::warn;
use crate::{Collector, flow::children, source::unparen};
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

pub(super) const BOXING: &str = "UnnecessaryBoxing";
pub(super) const UNBOXING: &str = "UnnecessaryUnboxing";

pub(super) fn check_invocation(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
    check_box: bool,
    check_unbox: bool,
) -> Result<()> {
    let Some(name_node) = node.child_by_field_name("name") else {
        return Ok(());
    };
    let name = &text[name_node.byte_range()];
    let Some(args_node) = node.child_by_field_name("arguments") else {
        return Ok(());
    };
    let args: Vec<_> = children(args_node).collect();

    // `UnnecessaryBoxing`: `Long.valueOf(primitive)` assigned to a `Long` variable/field/return.
    if check_box
        && name == "valueOf"
        && args.len() == 1
        && let Some(obj) = node.child_by_field_name("object")
        && let Some(expected_prim) = wrapper_primitive(&text[obj.byte_range()])
        && is_primitive_arg(r, file, args[0], expected_prim, text)
        && target_matches_wrapper(r, file, node, &text[obj.byte_range()], text)
    {
        warn(
            report,
            node,
            text,
            name_node.start_byte(),
            BOXING,
            "Unnecessary boxing".to_owned(),
        )?;
    }

    // `UnnecessaryUnboxing`: `wrapperExpr.longValue()` returned from a method returning `Long`,
    // or assigned to a `long`/`Long` target where auto-unboxing already happens.
    if check_unbox
        && args.is_empty()
        && let Some((wrapper_short, _prim)) = unbox_method_info(name)
        && let Some(obj) = node.child_by_field_name("object").map(unparen)
        && receiver_is_wrapper(r, file, obj, wrapper_short)
        && unboxing_context_is_redundant(node, wrapper_short, text)
    {
        warn(
            report,
            node,
            text,
            name_node.start_byte(),
            UNBOXING,
            "Unnecessary unboxing".to_owned(),
        )?;
    }
    Ok(())
}

fn wrapper_primitive(ty: &str) -> Option<&'static str> {
    match ty.trim() {
        "Boolean" | "java.lang.Boolean" => Some("boolean"),
        "Byte" | "java.lang.Byte" => Some("byte"),
        "Short" | "java.lang.Short" => Some("short"),
        "Character" | "java.lang.Character" => Some("char"),
        "Integer" | "java.lang.Integer" => Some("int"),
        "Long" | "java.lang.Long" => Some("long"),
        "Float" | "java.lang.Float" => Some("float"),
        "Double" | "java.lang.Double" => Some("double"),
        _ => None,
    }
}

fn unbox_method_info(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "booleanValue" => Some(("Boolean", "boolean")),
        "byteValue" => Some(("Byte", "byte")),
        "shortValue" => Some(("Short", "short")),
        "charValue" => Some(("Character", "char")),
        "intValue" => Some(("Integer", "int")),
        "longValue" => Some(("Long", "long")),
        "floatValue" => Some(("Float", "float")),
        "doubleValue" => Some(("Double", "double")),
        _ => None,
    }
}

fn is_primitive_arg(
    r: &mut Resolver<'_>,
    file: u32,
    arg: Node<'_>,
    expected_prim: &str,
    text: &str,
) -> bool {
    let arg = unparen(arg);
    let actual = match arg.kind() {
        "true" | "false" => Some("boolean".to_owned()),
        "character_literal" => Some("char".to_owned()),
        "decimal_integer_literal"
        | "hex_integer_literal"
        | "octal_integer_literal"
        | "binary_integer_literal" => {
            let s = &text[arg.byte_range()];
            Some(
                if s.ends_with(['L', 'l']) {
                    "long"
                } else {
                    "int"
                }
                .to_owned(),
            )
        }
        "decimal_floating_point_literal" | "hex_floating_point_literal" => {
            let s = &text[arg.byte_range()];
            Some(
                if s.ends_with(['f', 'F']) {
                    "float"
                } else {
                    "double"
                }
                .to_owned(),
            )
        }
        _ => {
            let anchor = match arg.kind() {
                "method_invocation" => arg.child_by_field_name("name").unwrap_or(arg),
                "field_access" => arg.child_by_field_name("field").unwrap_or(arg),
                _ => arg,
            };
            r.db.reference_at(file, anchor.start_byte() as u32)
                .and_then(|site| r.inferred_type(site))
        }
    };
    let Some(ty) = actual else {
        return false;
    };
    match expected_prim {
        "boolean" => ty == "boolean",
        "char" => ty == "char",
        "byte" => ty == "byte",
        "short" => matches!(ty.as_str(), "byte" | "short"),
        "int" => matches!(ty.as_str(), "byte" | "short" | "char" | "int"),
        "long" => matches!(ty.as_str(), "byte" | "short" | "char" | "int" | "long"),
        "float" => matches!(
            ty.as_str(),
            "byte" | "short" | "char" | "int" | "long" | "float"
        ),
        "double" => matches!(
            ty.as_str(),
            "byte" | "short" | "char" | "int" | "long" | "float" | "double"
        ),
        _ => false,
    }
}

fn target_matches_wrapper(
    r: &mut Resolver<'_>,
    file: u32,
    call: Node<'_>,
    wrapper_name: &str,
    text: &str,
) -> bool {
    let short = wrapper_name.rsplit('.').next().unwrap_or(wrapper_name);
    let Some(parent) = call.parent() else {
        return false;
    };
    match parent.kind() {
        "assignment_expression" if parent.child_by_field_name("right") == Some(call) => {
            let Some(lhs) = parent.child_by_field_name("left") else {
                return false;
            };
            let anchor = match lhs.kind() {
                "identifier" => lhs,
                "field_access" => lhs.child_by_field_name("field").unwrap_or(lhs),
                _ => return false,
            };
            r.db.reference_at(file, anchor.start_byte() as u32)
                .and_then(|site| r.inferred_type(site))
                .is_some_and(|ty| ty.rsplit('.').next() == Some(short))
        }
        "variable_declarator" if parent.child_by_field_name("value") == Some(call) => parent
            .parent()
            .and_then(|d| d.child_by_field_name("type"))
            .is_some_and(|t| text[t.byte_range()].rsplit('.').next() == Some(short)),
        _ => false,
    }
}

fn receiver_is_wrapper(
    r: &mut Resolver<'_>,
    file: u32,
    obj: Node<'_>,
    wrapper_short: &str,
) -> bool {
    let anchor = match obj.kind() {
        "method_invocation" => obj.child_by_field_name("name").unwrap_or(obj),
        "field_access" => obj.child_by_field_name("field").unwrap_or(obj),
        _ => obj,
    };
    r.db.reference_at(file, anchor.start_byte() as u32)
        .and_then(|site| r.inferred_type(site))
        .is_some_and(|ty| ty.rsplit('.').next() == Some(wrapper_short))
}

fn unboxing_context_is_redundant(call: Node<'_>, wrapper_short: &str, text: &str) -> bool {
    let Some(parent) = call.parent() else {
        return false;
    };
    if parent.kind() == "return_statement" {
        let mut anc = parent.parent();
        while let Some(a) = anc {
            match a.kind() {
                "method_declaration" => {
                    return a.child_by_field_name("type").is_some_and(|t| {
                        text[t.byte_range()].rsplit('.').next() == Some(wrapper_short)
                    });
                }
                "lambda_expression" | "class_declaration" | "class_body" => return false,
                _ => anc = a.parent(),
            }
        }
    }
    false
}
