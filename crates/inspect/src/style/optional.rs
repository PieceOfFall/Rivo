//! Mirrors IDEA's `OptionalGetWithoutIsPresentInspection`: flags `.get()` (or
//! `getAsInt`/`getAsLong`/`getAsDouble`) on a `java.util.Optional*` receiver
//! when no prior `isPresent()`/`isEmpty()` guard covers it and the receiver is
//! not guaranteed present (e.g. `Optional.of(...)`).
use super::{unparen, warn};
use crate::Collector;
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

pub(super) const RULE: &str = "OptionalGetWithoutIsPresent";

pub(super) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(name_node) = node.child_by_field_name("name") else {
        return Ok(());
    };
    let method = &text[name_node.byte_range()];
    let expected_type = match method {
        "get" => "java.util.Optional",
        "getAsInt" => "java.util.OptionalInt",
        "getAsLong" => "java.util.OptionalLong",
        "getAsDouble" => "java.util.OptionalDouble",
        _ => return Ok(()),
    };
    let Some(args) = node.child_by_field_name("arguments") else {
        return Ok(());
    };
    if args.named_child_count() != 0 {
        return Ok(());
    }
    let Some(recv) = node.child_by_field_name("object").map(unparen) else {
        return Ok(());
    };
    // `Optional.of(...)` is guaranteed present.
    if recv.kind() == "method_invocation"
        && recv
            .child_by_field_name("name")
            .is_some_and(|n| &text[n.byte_range()] == "of")
    {
        return Ok(());
    }
    let Some(call_ref) = r.db.reference_at(file, name_node.start_byte() as u32) else {
        return Ok(());
    };
    let Some(recv_ty) = r.receiver_type(call_ref) else {
        return Ok(());
    };
    let raw_ty = recv_ty.split('<').next().unwrap_or(&recv_ty);
    if raw_ty != expected_type {
        return Ok(());
    }
    let recv_text = text[recv.byte_range()].trim();
    if is_guarded_by_presence_check(node, recv_text, text) {
        return Ok(());
    }
    let short_type = expected_type.rsplit('.').next().unwrap_or("Optional");
    warn(
        report,
        node,
        text,
        name_node.start_byte(),
        RULE,
        format!("'{short_type}.{method}()' without 'isPresent()' check"),
    )
}

fn is_guarded_by_presence_check(call: Node<'_>, recv_text: &str, text: &str) -> bool {
    let is_present_pat = format!("{recv_text}.isPresent()");
    let is_empty_pat = format!("{recv_text}.isEmpty()");
    // 1. Check enclosing condition / short-circuit `&&` / ternary / `if` / `while` / `for`.
    let mut cur = call;
    while let Some(parent) = cur.parent() {
        match parent.kind() {
            "method_declaration" | "constructor_declaration" | "lambda_expression" => {
                // Check enclosing method/lambda body for any prior presence check or assertion
                // on the same receiver (`isPresentCallWithSameQualifierExists` + `assertThat(x).isPresent()`).
                let scope_prefix = &text[parent.start_byte()..call.start_byte()];
                if scope_prefix.contains(&is_present_pat)
                    || scope_prefix.contains(&is_empty_pat)
                    || scope_prefix.contains(&format!("assertThat({recv_text}).isPresent()"))
                    || scope_prefix.contains(&format!("assertThat({recv_text}).isNotEmpty()"))
                    || scope_prefix.contains(&format!("assertThat({recv_text}).hasValue"))
                {
                    return true;
                }
                break;
            }
            "if_statement" | "while_statement" | "ternary_expression" => {
                if let Some(cond) = parent.child_by_field_name("condition") {
                    let cond_text = &text[cond.byte_range()];
                    if cond_text.contains(&is_present_pat) || cond_text.contains(&is_empty_pat) {
                        return true;
                    }
                }
            }
            "binary_expression" => {
                if let Some(left) = parent.child_by_field_name("left")
                    && cur.start_byte() >= left.end_byte()
                {
                    let left_text = &text[left.byte_range()];
                    if left_text.contains(&is_present_pat) || left_text.contains(&is_empty_pat) {
                        return true;
                    }
                }
            }
            _ => {}
        }
        cur = parent;
    }
    false
}
