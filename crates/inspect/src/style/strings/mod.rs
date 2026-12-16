//! Java library contracts for strings. All suggestions are diagnostics only.
mod operations;
mod patterns;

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
pub(super) const RULES: [&str; 10] = [
    SIMPLIFY,
    EQUALS,
    SELF,
    VALUE_OF,
    NON_REGEX,
    DOT,
    EQUALITY,
    NEW,
    DATA,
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
