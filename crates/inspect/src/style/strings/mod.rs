//! Java library contracts for strings. All suggestions are diagnostics only.
mod buffers;
mod operations;
mod patterns;

pub(super) use buffers::{BUFFER_MAY_BE_BUILDER, BUFFER_REPLACEABLE_BY_STRING, check_local_buffer};

use super::{conditions, sizes, unparen, warn};
use crate::{Collector, flow::children};
use anyhow::Result;
use rivo_java::Resolver;
use rivo_syntax::{Lang, expression};
use tree_sitter::Node;

const SIMPLIFY: &str = "StringOperationCanBeSimplified";
const EQUALS: &str = "StringEqualsEmptyString";
const SELF: &str = "EqualsWithItself";
const VALUE_OF: &str = "UnnecessaryCallToStringValueOf";
const NON_REGEX: &str = "ReplaceAllNonRegex";
const DOT: &str = "ReplaceAllDot";
const EQUALITY: &str = "StringEquality";
const NEW: &str = "NewObjectEquality";
const DATA: &str = "DataFlowIssue";
const BUFFER_APPEND: &str = "StringConcatenationInsideStringBufferAppend";
pub(super) const TEXT_BLOCK: &str = "TextBlockMigration";
pub(super) const STRING_REPEAT: &str = "StringRepeatCanBeUsed";
pub(super) const RULES: [&str; 13] = [
    SIMPLIFY,
    EQUALS,
    SELF,
    VALUE_OF,
    NON_REGEX,
    DOT,
    EQUALITY,
    NEW,
    DATA,
    BUFFER_APPEND,
    TEXT_BLOCK,
    STRING_REPEAT,
    "ConstantValue",
];

pub(super) fn comparison(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(op) = node
        .child_by_field_name("operator")
        .filter(|n| matches!(n.kind(), "==" | "!="))
    else {
        return Ok(());
    };
    let (Some(left), Some(right)) = (
        node.child_by_field_name("left").map(unparen),
        node.child_by_field_name("right").map(unparen),
    ) else {
        return Ok(());
    };
    if [left, right].iter().any(|n| {
        matches!(
            n.kind(),
            "null_literal" | "true" | "false" | "decimal_integer_literal" | "character_literal"
        )
    }) {
        return Ok(());
    }
    let is_string = |n: Node<'_>, r: &mut Resolver<'_>| {
        n.kind() == "string_literal"
            || r.is_string_expression(
                file,
                n.start_byte() as u32,
                &expression(Lang::Java, text, Some(n)),
            )
    };
    if !is_string(left, r) || !is_string(right, r) {
        return Ok(());
    }
    let symbol = op.kind();
    warn(
        report,
        node,
        text,
        op.start_byte(),
        EQUALITY,
        format!("String values are compared using '{symbol}', not 'equals()'"),
    )?;
    for operand in [left, right] {
        if operand.kind() == "object_creation_expression" {
            warn(
                report,
                node,
                text,
                operand.start_byte(),
                NEW,
                format!("New object is compared using '{symbol}'"),
            )?;
        }
    }
    Ok(())
}

pub(super) fn constructor(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(ty) = node.child_by_field_name("type") else {
        return Ok(());
    };
    if !matches!(&text[ty.byte_range()], "java.lang.String" | "String") {
        return Ok(());
    }
    let start = ty.end_byte() - "String".len();
    let Some(api) =
        r.db.reference_at(file, start as u32)
            .and_then(|site| r.api_method(site, None))
    else {
        return Ok(());
    };
    if api.owner == "java.lang.String"
        && (api.params.is_empty() || api.params == ["java.lang.String"])
    {
        warn(
            report,
            node,
            text,
            start,
            SIMPLIFY,
            "'new String()' is redundant".into(),
        )?;
    }
    Ok(())
}

struct Call<'a, 'db, 'tree, 's> {
    r: &'a mut Resolver<'db>,
    file: u32,
    text: &'s str,
    node: Node<'tree>,
    receiver: Node<'tree>,
    name: Node<'tree>,
}

impl<'tree, 's> Call<'_, '_, 'tree, 's> {
    fn same(&mut self, a: Node<'tree>, b: Node<'tree>) -> bool {
        conditions::equivalent(self.r, self.file, self.text, a, b)
    }

    fn raw(&self, n: Node<'_>) -> &'s str {
        &self.text[n.byte_range()]
    }

    fn report(
        &self,
        out: &mut Collector<'_>,
        at: Node<'_>,
        rule: &str,
        message: impl Into<String>,
    ) -> Result<()> {
        warn(out, at, self.text, at.start_byte(), rule, message.into())
    }
}

pub(super) fn method(
    out: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(name) = node.child_by_field_name("name") else {
        return Ok(());
    };
    let method = &text[name.byte_range()];
    if method == "append" {
        return check_buffer_append(out, r, file, node, name, text);
    }
    if !matches!(
        method,
        "substring" | "toString" | "valueOf" | "equals" | "replaceAll" | "replace" | "split"
    ) {
        return Ok(());
    }
    let (Some(receiver), Some(arguments)) = (
        node.child_by_field_name("object"),
        node.child_by_field_name("arguments"),
    ) else {
        return Ok(());
    };
    let Some(site) = r.db.reference_at(file, name.start_byte() as u32) else {
        return Ok(());
    };
    if !r
        .receiver_type(site)
        .as_deref()
        .is_some_and(|t| matches!(t, "String" | "java.lang.String"))
        || !r
            .api_method(site, None)
            .is_some_and(|m| m.owner == "java.lang.String")
    {
        return Ok(());
    }
    let mut args = children(arguments);
    let mut call = Call {
        r,
        file,
        text,
        node,
        receiver,
        name,
    };
    match (method,args.next(),args.next()) {
        ("toString",None,None)=>call.redundant(out),
        ("substring",Some(start),end)=>call.substring(out,start,end),
        ("equals",Some(arg),None)=>call.equals(out,arg),
        ("valueOf",Some(arg),None) if arg.kind()=="string_literal"=>call.report(out,node,VALUE_OF,"Unnecessary 'String.valueOf()' call"),
        ("replace",Some(first),Some(second)) if call.same(first,second)=>call.report(out,name,DATA,
            "Arguments of 'replace' are the same. Calling this method with the same arguments is meaningless"),
        ("replaceAll"|"split",Some(pattern),value)=>call.pattern(out,pattern,value),
        _=>Ok(()),
    }
}

fn check_buffer_append(
    out: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    name: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(arguments) = node.child_by_field_name("arguments") else {
        return Ok(());
    };
    let mut args = children(arguments);
    let (Some(arg), None) = (args.next(), args.next()) else {
        return Ok(());
    };
    let expr = unparen(arg);
    if expr.kind() != "binary_expression"
        || !expr
            .child_by_field_name("operator")
            .is_some_and(|op| op.kind() == "+")
    {
        return Ok(());
    }
    if !is_non_constant_string_concat(expr, r, file, text) {
        return Ok(());
    }
    let Some(site) = r.db.reference_at(file, name.start_byte() as u32) else {
        return Ok(());
    };
    let Some(recv_ty) = r.receiver_type(site) else {
        return Ok(());
    };
    let short_cls = match recv_ty.as_str() {
        "StringBuilder" | "java.lang.StringBuilder" => "StringBuilder",
        "StringBuffer" | "java.lang.StringBuffer" => "StringBuffer",
        _ => return Ok(()),
    };
    warn(
        out,
        node,
        text,
        name.start_byte(),
        BUFFER_APPEND,
        format!("String concatenation as argument to '{short_cls}.append()' call"),
    )
}

fn is_non_constant_string_concat(
    node: Node<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    text: &str,
) -> bool {
    let mut has_string = false;
    let mut has_non_literal = false;
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        let cur = unparen(cur);
        if cur.kind() == "binary_expression"
            && cur
                .child_by_field_name("operator")
                .is_some_and(|op| op.kind() == "+")
        {
            if let Some(left) = cur.child_by_field_name("left") {
                stack.push(left);
            }
            if let Some(right) = cur.child_by_field_name("right") {
                stack.push(right);
            }
            continue;
        }
        match cur.kind() {
            "string_literal" | "text_block" => has_string = true,
            "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "character_literal"
            | "true"
            | "false"
            | "null_literal" => {}
            _ => {
                has_non_literal = true;
                if !has_string
                    && r.is_string_expression(
                        file,
                        cur.start_byte() as u32,
                        &expression(Lang::Java, text, Some(cur)),
                    )
                {
                    has_string = true;
                }
            }
        }
    }
    has_string && has_non_literal
}

/// Mirrors IDEA's `TextBlockMigrationInspection.visitPolyadicExpression` (Java 15+):
/// a `+` concatenation of non-text-block string literals containing > 1 `\n` escape
/// and no embedded comments highlights the first `\n`.
pub(super) fn text_block(
    report: &mut Collector<'_>,
    node: Node<'_>,
    text: &str,
    level: Option<u16>,
) -> Result<()> {
    if level.is_none_or(|v| v < 15) {
        return Ok(());
    }
    if node
        .child_by_field_name("operator")
        .is_none_or(|op| op.kind() != "+")
    {
        return Ok(());
    }
    // Only inspect the outermost `+` concatenation.
    if let Some(mut parent) = node.parent() {
        while parent.kind() == "parenthesized_expression" {
            let Some(up) = parent.parent() else {
                break;
            };
            parent = up;
        }
        if parent.kind() == "binary_expression"
            && parent
                .child_by_field_name("operator")
                .is_some_and(|op| op.kind() == "+")
        {
            return Ok(());
        }
    }
    let mut operands = Vec::new();
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        let cur = unparen(cur);
        if cur.kind() == "binary_expression"
            && cur
                .child_by_field_name("operator")
                .is_some_and(|op| op.kind() == "+")
        {
            let mut cursor = cur.walk();
            for child in cur.children(&mut cursor) {
                if matches!(child.kind(), "line_comment" | "block_comment") {
                    return Ok(());
                }
            }
            let (Some(left), Some(right)) = (
                cur.child_by_field_name("left"),
                cur.child_by_field_name("right"),
            ) else {
                return Ok(());
            };
            stack.push(right);
            stack.push(left);
        } else if cur.kind() == "string_literal" && !text[cur.byte_range()].starts_with("\"\"\"") {
            operands.push(cur);
        } else {
            return Ok(());
        }
    }
    if operands.len() < 2 {
        return Ok(());
    }
    let mut newlines = 0usize;
    let mut first_nl_offset = None;
    for lit in operands {
        let raw = &text[lit.byte_range()];
        let bytes = raw.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'n' {
                    if first_nl_offset.is_none() {
                        first_nl_offset = Some(lit.start_byte() + i);
                    }
                    newlines += 1;
                    if newlines > 1 {
                        break;
                    }
                }
                i += 2;
            } else {
                i += 1;
            }
        }
        if newlines > 1 {
            break;
        }
    }
    if newlines > 1
        && let Some(offset) = first_nl_offset
    {
        warn(
            report,
            node,
            text,
            offset,
            TEXT_BLOCK,
            "Concatenation can be replaced with text block".to_owned(),
        )?;
    }
    Ok(())
}

/// Mirrors IDEA's `StringRepeatCanBeUsedInspection.visitForStatement` (Java 11+):
/// a simple counting `for` loop whose body is a single `sb.append(arg)` call on a
/// `StringBuilder`/`StringBuffer` without using the counter variable or side effects.
pub(super) fn string_repeat(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
    level: Option<u16>,
) -> Result<()> {
    let Some(ver) = level.filter(|&v| v >= 11) else {
        return Ok(());
    };
    let (Some(init), Some(cond), Some(update), Some(body)) = (
        node.child_by_field_name("init"),
        node.child_by_field_name("condition"),
        node.child_by_field_name("update"),
        node.child_by_field_name("body"),
    ) else {
        return Ok(());
    };
    // Must be `int i = ...;` (not `long`).
    if init.kind() != "local_variable_declaration" {
        return Ok(());
    }
    let Some(ty_node) = init.child_by_field_name("type") else {
        return Ok(());
    };
    if !matches!(
        &text[ty_node.byte_range()],
        "int" | "short" | "byte" | "char"
    ) {
        return Ok(());
    }
    let mut declarators = Vec::new();
    let mut ic = init.walk();
    for ch in init.named_children(&mut ic) {
        if ch.kind() == "variable_declarator" {
            declarators.push(ch);
        }
    }
    if declarators.len() != 1 {
        return Ok(());
    }
    let Some(counter_node) = declarators[0].child_by_field_name("name") else {
        return Ok(());
    };
    if declarators[0].child_by_field_name("value").is_none() {
        return Ok(());
    }
    let counter = &text[counter_node.byte_range()];
    let Some(descending) = counting_update_direction(update, counter, text) else {
        return Ok(());
    };
    if !counting_condition_matches(cond, counter, descending, text) {
        return Ok(());
    }
    let Some(stmt) = unwrap_single_statement(body) else {
        return Ok(());
    };
    if stmt.kind() != "expression_statement" {
        return Ok(());
    }
    let Some(call) = children(stmt)
        .next()
        .filter(|n| n.kind() == "method_invocation")
    else {
        return Ok(());
    };
    if call
        .child_by_field_name("name")
        .is_none_or(|n| &text[n.byte_range()] != "append")
    {
        return Ok(());
    }
    let Some(qual) = call.child_by_field_name("object").map(unparen) else {
        return Ok(());
    };
    if qual.kind() != "identifier" {
        return Ok(());
    }
    let Some(args_node) = call.child_by_field_name("arguments") else {
        return Ok(());
    };
    let args: Vec<_> = children(args_node).collect();
    if args.len() != 1 {
        return Ok(());
    }
    let arg = unparen(args[0]);
    if contains_identifier(call, counter, text) || !is_side_effect_free(arg) {
        return Ok(());
    }
    let Some(name_node) = call.child_by_field_name("name") else {
        return Ok(());
    };
    let Some(site) = r.db.reference_at(file, name_node.start_byte() as u32) else {
        return Ok(());
    };
    let Some(qual_ty) = r.receiver_type(site) else {
        return Ok(());
    };
    let builder_short = match qual_ty.split('<').next().unwrap_or(&qual_ty) {
        "java.lang.StringBuilder" | "StringBuilder" => "StringBuilder",
        "java.lang.StringBuffer" | "StringBuffer" => "StringBuffer",
        "java.lang.AbstractStringBuilder" | "AbstractStringBuilder" => "AbstractStringBuilder",
        _ => return Ok(()),
    };
    let message = if ver >= 21 {
        format!("Can be replaced with '{builder_short}.repeat()'")
    } else {
        "Can be replaced with 'String.repeat()'".to_owned()
    };
    warn(
        report,
        node,
        text,
        node.start_byte(),
        STRING_REPEAT,
        message,
    )
}

fn counting_update_direction(update: Node<'_>, counter: &str, text: &str) -> Option<bool> {
    let update = unparen(update);
    match update.kind() {
        "update_expression" => {
            let raw = text[update.byte_range()].trim();
            if raw == format!("{counter}++") || raw == format!("++{counter}") {
                Some(false)
            } else if raw == format!("{counter}--") || raw == format!("--{counter}") {
                Some(true)
            } else {
                None
            }
        }
        "assignment_expression" => {
            let left = update.child_by_field_name("left").map(unparen)?;
            if left.kind() != "identifier" || &text[left.byte_range()] != counter {
                return None;
            }
            let op = update.child_by_field_name("operator")?.kind();
            let right = update.child_by_field_name("right").map(unparen)?;
            match op {
                "+=" if &text[right.byte_range()] == "1" => Some(false),
                "-=" if &text[right.byte_range()] == "1" => Some(true),
                "=" if right.kind() == "binary_expression" => {
                    let b_op = right.child_by_field_name("operator")?.kind();
                    let l = right.child_by_field_name("left").map(unparen)?;
                    let r_node = right.child_by_field_name("right").map(unparen)?;
                    let l_txt = &text[l.byte_range()];
                    let r_txt = &text[r_node.byte_range()];
                    if b_op == "+"
                        && ((l_txt == counter && r_txt == "1")
                            || (r_txt == counter && l_txt == "1"))
                    {
                        Some(false)
                    } else if b_op == "-" && l_txt == counter && r_txt == "1" {
                        Some(true)
                    } else {
                        None
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn counting_condition_matches(cond: Node<'_>, counter: &str, descending: bool, text: &str) -> bool {
    let cond = unparen(cond);
    if cond.kind() != "binary_expression" {
        return false;
    }
    let (Some(op), Some(left), Some(right)) = (
        cond.child_by_field_name("operator"),
        cond.child_by_field_name("left").map(unparen),
        cond.child_by_field_name("right").map(unparen),
    ) else {
        return false;
    };
    let left_is_counter = left.kind() == "identifier" && &text[left.byte_range()] == counter;
    let right_is_counter = right.kind() == "identifier" && &text[right.byte_range()] == counter;
    if left_is_counter == right_is_counter {
        return false;
    }
    matches!(
        (descending, left_is_counter, op.kind()),
        (false, true, "<" | "<=" | "!=")
            | (false, false, ">" | ">=" | "!=")
            | (true, true, ">" | ">=" | "!=")
            | (true, false, "<" | "<=" | "!=")
    )
}

fn unwrap_single_statement(mut body: Node<'_>) -> Option<Node<'_>> {
    while body.kind() == "block" {
        let mut stmts = children(body);
        let first = stmts.next()?;
        if stmts.next().is_some() {
            return None;
        }
        body = first;
    }
    Some(body)
}

fn contains_identifier(node: Node<'_>, name: &str, text: &str) -> bool {
    if node.kind() == "identifier" && &text[node.byte_range()] == name {
        return true;
    }
    let mut cursor = node.walk();
    for ch in node.children(&mut cursor) {
        if contains_identifier(ch, name, text) {
            return true;
        }
    }
    false
}

fn is_side_effect_free(node: Node<'_>) -> bool {
    let node = unparen(node);
    match node.kind() {
        "identifier"
        | "string_literal"
        | "text_block"
        | "character_literal"
        | "decimal_integer_literal"
        | "hex_integer_literal"
        | "octal_integer_literal"
        | "binary_integer_literal"
        | "decimal_floating_point_literal"
        | "hex_floating_point_literal"
        | "true"
        | "false"
        | "null_literal" => true,
        "field_access" => node
            .child_by_field_name("object")
            .is_none_or(is_side_effect_free),
        "unary_expression" => node
            .child_by_field_name("operand")
            .is_some_and(is_side_effect_free),
        "cast_expression" => node
            .child_by_field_name("value")
            .is_some_and(is_side_effect_free),
        "binary_expression" => {
            node.child_by_field_name("left")
                .is_some_and(is_side_effect_free)
                && node
                    .child_by_field_name("right")
                    .is_some_and(is_side_effect_free)
        }
        _ => false,
    }
}
