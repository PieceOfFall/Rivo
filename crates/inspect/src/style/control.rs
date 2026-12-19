//! Count only the labels of the current switch, never the statements inside
//! its case groups. Value-producing expressions have different rules.
use super::{DEFAULT, EMPTY, FEW, warn};
use crate::{Collector, flow::children, source::switch_statement};
use anyhow::Result;
use tree_sitter::Node;

pub(super) fn switch(report: &mut Collector<'_>, node: Node<'_>, text: &str) -> Result<()> {
    let Some(body) = node.child_by_field_name("body") else {
        return Ok(());
    };
    let mut count = 0;
    let mut default = None;
    for (n, label) in children(body)
        .filter(|group| matches!(group.kind(), "switch_block_statement_group" | "switch_rule"))
        .flat_map(children)
        .filter(|label| label.kind() == "switch_label")
        .enumerate()
    {
        if n.is_multiple_of(256) {
            report.budget.check()?;
        }
        if label
            .child(0)
            .is_some_and(|first| first.kind() == "default")
        {
            default = Some(label);
        } else {
            // Multiple comma-separated case values share a label on newer JDKs.
            count += children(label)
                .filter(|n| n.kind() != "guard")
                .take(2)
                .count()
                .max(1);
            if let Some(earlier) = default.take() {
                warn(
                    report,
                    earlier,
                    text,
                    earlier.start_byte(),
                    DEFAULT,
                    "'default' branch not last case in 'switch' statement".into(),
                )?;
            }
        }
    }
    if !switch_statement(node) {
        return Ok(());
    }
    let (rule, message) = match count {
        0 if default.is_some() => (FEW, "'switch' statement has only 'default' case"),
        0 => (EMPTY, "'switch' statement has empty body"),
        1 => (
            FEW,
            "'switch' statement has too few case labels (1), and should probably be replaced with an 'if' statement",
        ),
        _ => return Ok(()),
    };
    warn(report, node, text, node.start_byte(), rule, message.into())
}

fn empty(node: Node<'_>, field: &str) -> bool {
    node.child_by_field_name(field).is_some_and(|b| {
        b.kind() == ";" || (b.kind() == "block" && children(b).all(|n| n.kind() == ";"))
    })
}

pub(super) fn empty_body(report: &mut Collector<'_>, node: Node<'_>, text: &str) -> Result<()> {
    let (field, keyword) = match node.kind() {
        "if_statement" => ("consequence", "if"),
        "while_statement" => ("body", "while"),
        "do_statement" => ("body", "do"),
        _ => ("body", "for"),
    };
    if empty(node, field) {
        warn(
            report,
            node,
            text,
            node.start_byte(),
            EMPTY,
            format!("'{keyword}' statement has empty body"),
        )?;
    } else if keyword == "if"
        && empty(node, "alternative")
        && let Some(otherwise) = node.children(&mut node.walk()).find(|n| n.kind() == "else")
    {
        warn(
            report,
            node,
            text,
            otherwise.start_byte(),
            EMPTY,
            "'else' statement has empty body".into(),
        )?;
    }
    Ok(())
}

// Semicolons that terminate declarations and expressions are children of
// those statements. Only direct block children are standalone empty statements.
pub(super) fn extra_semicolons(
    report: &mut Collector<'_>,
    block: Node<'_>,
    text: &str,
) -> Result<()> {
    for semi in children(block).filter(|n| n.kind() == ";") {
        warn(
            report,
            semi,
            text,
            semi.start_byte(),
            "UnnecessarySemicolon",
            "Unnecessary semicolon ';'".into(),
        )?;
        if report.problems.len() >= 1000 {
            break;
        }
    }
    Ok(())
}

pub(super) const IDENTICAL_BRANCHES: &str = "IfStatementWithIdenticalBranches";

/// Mirrors IDEA's `IfStatementWithIdenticalBranchesInspection` (`CommonPartType.WHOLE_BRANCH`):
/// when an `if`/`else` has one single-exit branch (`return <lit/ident>;` or `throw ...;`)
/// and the other branch ends with the exact same statement, the common tail can be extracted
/// removing the shorter branch.
pub(super) fn identical_branches(
    report: &mut Collector<'_>,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    if node.parent().is_some_and(|p| {
        p.kind() == "if_statement" && p.child_by_field_name("alternative") == Some(node)
    }) {
        return Ok(());
    }
    let (Some(con), Some(alt)) = (
        node.child_by_field_name("consequence"),
        node.child_by_field_name("alternative"),
    ) else {
        return Ok(());
    };
    if alt.kind() == "if_statement" {
        return Ok(());
    }
    let then_stmts = branch_statements(con);
    let else_stmts = branch_statements(alt);
    let (short, long) = if then_stmts.len() == 1 && else_stmts.len() >= 2 {
        (then_stmts[0], &else_stmts)
    } else if else_stmts.len() == 1 && then_stmts.len() >= 2 {
        (else_stmts[0], &then_stmts)
    } else {
        return Ok(());
    };
    if !matches!(short.kind(), "return_statement" | "throw_statement") {
        return Ok(());
    }
    let Some(&last) = long.last() else {
        return Ok(());
    };
    if normalized_stmt(short, text) == normalized_stmt(last, text) {
        warn(
            report,
            node,
            text,
            node.start_byte(),
            IDENTICAL_BRANCHES,
            "Common part can be extracted removing branch".into(),
        )?;
    }
    Ok(())
}

fn branch_statements(branch: Node<'_>) -> Vec<Node<'_>> {
    if branch.kind() == "block" {
        children(branch).collect()
    } else {
        vec![branch]
    }
}

fn normalized_stmt(node: Node<'_>, text: &str) -> String {
    text[node.byte_range()]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) const EMPTY_CATCH: &str = "EmptyCatchBlock";

/// Mirrors IDEA's `EmptyCatchBlockInspection`: flags `catch (...) {}` blocks
/// containing neither statements nor comments, unless the catch parameter is
/// named `ignore`/`ignored` (or `expected` in a test method).
pub(super) fn empty_catch(report: &mut Collector<'_>, node: Node<'_>, text: &str) -> Result<()> {
    let Some(body) = node.child_by_field_name("body") else {
        return Ok(());
    };
    if body.kind() != "block" {
        return Ok(());
    }
    // In tree-sitter-java, a truly empty block `{}` with no comments and no statements
    // has exactly 2 children: `{` and `}`.
    if body.child_count() != 2 {
        return Ok(());
    }
    let mut c = node.walk();
    for ch in node.named_children(&mut c) {
        if ch.kind() == "catch_formal_parameter"
            && let Some(param_name) = ch.child_by_field_name("name")
        {
            let name = text[param_name.byte_range()].to_ascii_lowercase();
            if name == "ignore" || name == "ignored" || name == "expected" {
                return Ok(());
            }
        }
    }
    warn(
        report,
        node,
        text,
        node.start_byte(),
        EMPTY_CATCH,
        "Empty 'catch' block".into(),
    )
}

pub(super) const INT_MUL_TO_LONG: &str = "IntegerMultiplicationImplicitCastToLong";

/// Mirrors IDEA's `IntegerMultiplicationImplicitCastToLongInspection`: flags an
/// `int` multiplication expression (`a * b` or `a * b * c`) that is implicitly
/// widened to `long` (e.g. compared to a `long`, assigned/initialized to a `long`,
/// or returned from a `long` method).
pub(super) fn int_mul_to_long(
    report: &mut Collector<'_>,
    r: &mut rivo_java::Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(op) = node.child_by_field_name("operator") else {
        return Ok(());
    };
    if op.kind() != "*" {
        return Ok(());
    }
    // Only report on the outermost `*` expression in a multiplication chain.
    if node.parent().is_some_and(|p| {
        p.kind() == "binary_expression"
            && p.child_by_field_name("operator")
                .is_some_and(|o| o.kind() == "*")
    }) {
        return Ok(());
    }
    // Verify the multiplication itself has type `int`.
    let expr = rivo_syntax::expression(rivo_syntax::Lang::Java, text, Some(node));
    if r.expr_type_name(file, node.start_byte() as u32, &expr)
        .as_deref()
        != Some("int")
    {
        return Ok(());
    }
    // Skip pure compile-time constant expressions that do not overflow `int`? IDEA skips
    // compile-time constants that fit in `int` unless a variable is involved.
    if is_all_literals(node) {
        return Ok(());
    }
    if !is_implicitly_widened_to_long(node, r, file, text) {
        return Ok(());
    }
    let snippet = text[node.byte_range()].trim();
    warn(
        report,
        node,
        text,
        node.start_byte(),
        INT_MUL_TO_LONG,
        format!("{snippet}: integer multiplication implicitly cast to long"),
    )
}

fn is_all_literals(node: Node<'_>) -> bool {
    match node.kind() {
        "decimal_integer_literal"
        | "hex_integer_literal"
        | "octal_integer_literal"
        | "binary_integer_literal"
        | "character_literal" => true,
        "parenthesized_expression" | "unary_expression" => {
            let mut c = node.walk();
            node.named_children(&mut c).all(is_all_literals)
        }
        "binary_expression" => {
            node.child_by_field_name("left")
                .is_some_and(is_all_literals)
                && node
                    .child_by_field_name("right")
                    .is_some_and(is_all_literals)
        }
        _ => false,
    }
}

fn is_implicitly_widened_to_long(
    node: Node<'_>,
    r: &mut rivo_java::Resolver<'_>,
    file: u32,
    text: &str,
) -> bool {
    let mut cur = node;
    while let Some(parent) = cur.parent() {
        if parent.kind() == "parenthesized_expression" {
            cur = parent;
            continue;
        }
        match parent.kind() {
            "binary_expression" => {
                let Some(op) = parent.child_by_field_name("operator") else {
                    return false;
                };
                if !matches!(
                    op.kind(),
                    "<" | "<=" | ">" | ">=" | "==" | "!=" | "+" | "-" | "/" | "%" | "&" | "|" | "^"
                ) {
                    return false;
                }
                let other = if parent
                    .child_by_field_name("left")
                    .is_some_and(|l| l.id() == cur.id())
                {
                    parent.child_by_field_name("right")
                } else {
                    parent.child_by_field_name("left")
                };
                let Some(other) = other else {
                    return false;
                };
                let o_expr = rivo_syntax::expression(rivo_syntax::Lang::Java, text, Some(other));
                return r
                    .expr_type_name(file, other.start_byte() as u32, &o_expr)
                    .as_deref()
                    == Some("long");
            }
            "variable_declarator" => {
                if parent
                    .child_by_field_name("value")
                    .is_none_or(|v| v.id() != cur.id())
                {
                    return false;
                }
                return parent
                    .parent()
                    .and_then(|decl| decl.child_by_field_name("type"))
                    .is_some_and(|t| matches!(&text[t.byte_range()], "long" | "Long"));
            }
            "assignment_expression" => {
                if parent
                    .child_by_field_name("right")
                    .is_none_or(|v| v.id() != cur.id())
                {
                    return false;
                }
                let Some(lhs) = parent.child_by_field_name("left") else {
                    return false;
                };
                let l_expr = rivo_syntax::expression(rivo_syntax::Lang::Java, text, Some(lhs));
                return matches!(
                    r.expr_type_name(file, lhs.start_byte() as u32, &l_expr)
                        .as_deref(),
                    Some("long" | "java.lang.Long")
                );
            }
            "return_statement" => {
                let mut anc = parent.parent();
                while let Some(a) = anc {
                    if a.kind() == "method_declaration" {
                        return a
                            .child_by_field_name("type")
                            .is_some_and(|t| matches!(&text[t.byte_range()], "long" | "Long"));
                    }
                    if matches!(a.kind(), "lambda_expression" | "class_body") {
                        return false;
                    }
                    anc = a.parent();
                }
                return false;
            }
            _ => return false,
        }
    }
    false
}
