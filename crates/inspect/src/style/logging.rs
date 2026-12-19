//! Mirrors IDEA's `LoggingPlaceholderCountMatchesArgumentCountInspection` for
//! SLF4J `org.slf4j.Logger` calls (`trace`, `debug`, `info`, `warn`, `error`).
use super::warn;
use crate::Collector;
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

pub(super) const RULE: &str = "LoggingPlaceholderCountMatchesArgumentCount";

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
    if !matches!(method, "trace" | "debug" | "info" | "warn" | "error") {
        return Ok(());
    }
    let Some(call_ref) = r.db.reference_at(file, name_node.start_byte() as u32) else {
        return Ok(());
    };
    let (recv_ty, arg_tys) = r.call_types(call_ref);
    if recv_ty.as_deref() != Some("org.slf4j.Logger") {
        return Ok(());
    }
    let Some(arg_list) = node.child_by_field_name("arguments") else {
        return Ok(());
    };
    let mut args = Vec::new();
    let mut c = arg_list.walk();
    for ch in arg_list.named_children(&mut c) {
        if !matches!(ch.kind(), "line_comment" | "block_comment") {
            args.push(ch);
        }
    }
    if args.is_empty() {
        return Ok(());
    }
    // Optional leading `org.slf4j.Marker` parameter.
    let fmt_idx = if args[0].kind() == "string_literal" {
        0
    } else if args.len() >= 2
        && args[1].kind() == "string_literal"
        && arg_tys.first().and_then(|t| t.as_deref()) == Some("org.slf4j.Marker")
    {
        1
    } else {
        return Ok(());
    };
    let fmt_node = args[fmt_idx];
    let raw = &text[fmt_node.byte_range()];
    let Some(inner) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return Ok(());
    };
    let placeholders = count_slf4j_placeholders(inner);
    let value_args = &args[fmt_idx + 1..];
    if value_args.is_empty() && placeholders == 0 {
        return Ok(());
    }
    let value_arg_tys = arg_tys.get(fmt_idx + 1..).unwrap_or(&[]);
    // Single `Object[]` / varargs array argument: cannot determine static count.
    if value_args.len() == 1
        && value_arg_tys
            .first()
            .and_then(|t| t.as_deref())
            .is_some_and(|t| t.ends_with("[]"))
    {
        return Ok(());
    }
    // SLF4J treats a trailing `Throwable` argument as the exception stacktrace parameter
    // (not a `{}` placeholder value).
    let trailing_throwable = value_arg_tys
        .last()
        .and_then(|t| t.as_deref())
        .is_some_and(|t| {
            let base = t.split('<').next().unwrap_or(t);
            !base.ends_with("[]")
                && (matches!(
                    base,
                    "java.lang.Throwable"
                        | "java.lang.Exception"
                        | "java.lang.RuntimeException"
                        | "java.lang.Error"
                ) || r.exception_is_a(file, base, "java.lang.Throwable") == Some(true))
        });
    let provided = if trailing_throwable {
        value_args.len() - 1
    } else {
        value_args.len()
    };
    if provided < placeholders {
        warn(
            report,
            node,
            text,
            fmt_node.start_byte(),
            RULE,
            format!(
                "Fewer arguments provided ({provided}) than placeholders specified ({placeholders})"
            ),
        )?;
    } else if provided > placeholders && !trailing_throwable {
        warn(
            report,
            node,
            text,
            fmt_node.start_byte(),
            RULE,
            format!(
                "More arguments provided ({provided}) than placeholders specified ({placeholders})"
            ),
        )?;
    }
    Ok(())
}

/// Count unescaped `{}` placeholders per SLF4J `MessageFormatter`:
/// `\{}` is escaped, `\\{}` is an escaped backslash followed by a real placeholder.
fn count_slf4j_placeholders(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut count = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'{' && bytes[i + 1] == b'}' {
            // In Java source literal, an escaped backslash is `\\` (2 source chars = 1 runtime `\`).
            let mut backslashes = 0usize;
            let mut j = i;
            while j >= 2 && bytes[j - 1] == b'\\' && bytes[j - 2] == b'\\' {
                backslashes += 1;
                j -= 2;
            }
            if backslashes.is_multiple_of(2) {
                count += 1;
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    count
}
