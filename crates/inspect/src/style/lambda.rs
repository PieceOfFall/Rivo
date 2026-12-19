//! Mirrors IDEA's `CodeBlock2Expr` (`Statement lambda can be replaced with
//! expression lambda`) and `Convert2MethodRef` (`Lambda can be replaced with
//! method reference`).
use super::warn;
use crate::{Collector, flow::children, source::unparen};
use anyhow::Result;
use tree_sitter::Node;

pub(super) const BLOCK_TO_EXPR: &str = "CodeBlock2Expr";
pub(super) const TO_METHOD_REF: &str = "Convert2MethodRef";

pub(super) fn check(
    report: &mut Collector<'_>,
    node: Node<'_>,
    text: &str,
    check_block: bool,
    check_mref: bool,
) -> Result<()> {
    let Some(body) = node.child_by_field_name("body") else {
        return Ok(());
    };
    if check_block && body.kind() == "block" {
        // Must contain exactly 1 statement and no comments inside the block.
        let mut has_comment = false;
        let mut c = body.walk();
        for ch in body.children(&mut c) {
            if matches!(ch.kind(), "line_comment" | "block_comment") {
                has_comment = true;
                break;
            }
        }
        if !has_comment {
            let mut stmts = children(body);
            if let (Some(only), None) = (stmts.next(), stmts.next()) {
                let collapsible = match only.kind() {
                    "return_statement" => children(only).next().is_some(),
                    "expression_statement" => children(only).next().is_some_and(|e| {
                        matches!(
                            e.kind(),
                            "method_invocation"
                                | "object_creation_expression"
                                | "assignment_expression"
                                | "update_expression"
                        )
                    }),
                    _ => false,
                };
                if collapsible {
                    warn(
                        report,
                        node,
                        text,
                        body.start_byte(),
                        BLOCK_TO_EXPR,
                        "Statement lambda can be replaced with expression lambda".to_owned(),
                    )?;
                }
            }
        }
    }
    if check_mref && body.kind() != "block" {
        let params = lambda_param_names(node, text);
        let expr = unparen(body);
        if expr.kind() == "method_invocation" && can_be_method_ref(expr, &params, text) {
            warn(
                report,
                node,
                text,
                expr.start_byte(),
                TO_METHOD_REF,
                "Lambda can be replaced with method reference".to_owned(),
            )?;
        }
    }
    Ok(())
}

fn lambda_param_names<'a>(lambda: Node<'a>, text: &'a str) -> Vec<&'a str> {
    let Some(params) = lambda.child_by_field_name("parameters") else {
        return Vec::new();
    };
    match params.kind() {
        "identifier" => vec![&text[params.byte_range()]],
        "inferred_parameters" | "formal_parameters" => {
            let mut out = Vec::new();
            let mut c = params.walk();
            for ch in params.named_children(&mut c) {
                match ch.kind() {
                    "identifier" => out.push(&text[ch.byte_range()]),
                    "formal_parameter" => {
                        if let Some(n) = ch.child_by_field_name("name") {
                            out.push(&text[n.byte_range()]);
                        }
                    }
                    _ => {}
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// Conservative match for `() -> obj.foo()` or `x -> obj.foo(x)` or `(a, b) -> obj.foo(a, b)`
/// where `obj` is a side-effect-free simple identifier / `this` not referencing any lambda param.
fn can_be_method_ref(call: Node<'_>, params: &[&str], text: &str) -> bool {
    let Some(args_node) = call.child_by_field_name("arguments") else {
        return false;
    };
    let args: Vec<_> = children(args_node).map(unparen).collect();
    if args.len() != params.len() {
        return false;
    }
    for (&arg, &pname) in args.iter().zip(params) {
        if arg.kind() != "identifier" || &text[arg.byte_range()] != pname {
            return false;
        }
    }
    match call.child_by_field_name("object").map(unparen) {
        None => true,
        Some(obj) if obj.kind() == "this" => true,
        Some(obj) if obj.kind() == "identifier" => {
            let name = &text[obj.byte_range()];
            !params.contains(&name)
        }
        _ => false,
    }
}
