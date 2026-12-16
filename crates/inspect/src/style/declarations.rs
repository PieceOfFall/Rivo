use super::{ARRAY, CHARACTERS, warn};
use crate::Collector;
use anyhow::Result;
use tree_sitter::Node;

pub(super) fn array(report: &mut Collector<'_>, dims: Node<'_>, text: &str) -> Result<()> {
    let Some(decl) = dims.parent() else {
        return Ok(());
    };
    // Standard Java brackets belong to the array_type, even in a mixed
    // declaration such as int[] a, b[]. Only visit brackets on the target.
    let category = match decl.kind() {
        "variable_declarator" => match decl.parent().map(|p| p.kind()) {
            Some("field_declaration" | "constant_declaration") => "Field",
            Some("local_variable_declaration") => "Local variable",
            _ => return Ok(()),
        },
        "enhanced_for_statement" | "formal_parameter" => "Parameter",
        "method_declaration" => "Method",
        _ => return Ok(()),
    };
    let Some(id) = decl.child_by_field_name("name") else {
        return Ok(());
    };
    let name = &text[id.byte_range()];
    let description = if category == "Method" {
        format!("Method '{name}()' has C-style array return type declaration")
    } else {
        format!("{category} '{name}' has C-style array type declaration")
    };
    warn(report, dims, text, dims.start_byte(), ARRAY, description)
}

pub(super) fn identifier(report: &mut Collector<'_>, id: Node<'_>, text: &str) -> Result<()> {
    let name = &text[id.byte_range()];
    if name.contains("\\u") {
        for (offset, raw, decoded) in rivo_syntax::identifier_escapes(name) {
            if report.problems.len() >= 1000 {
                break;
            }
            warn(
                report,
                id,
                text,
                id.start_byte() + offset,
                "UnnecessaryUnicodeEscape",
                format!("Unicode escape sequence '{raw}' can be replaced with '{decoded}'"),
            )?;
        }
    }
    if name.is_ascii() {
        return Ok(());
    }
    if id
        .parent()
        .is_some_and(|p| matches!(p.kind(), "break_statement" | "continue_statement"))
    {
        return Ok(());
    }
    let mixed = name.bytes().any(|b| b.is_ascii_alphabetic());
    let mut previous_ascii = true;
    for (offset, ch) in name.char_indices() {
        if offset.is_multiple_of(1024) {
            report.budget.check()?;
        }
        if !ch.is_ascii() && previous_ascii {
            let at = id.start_byte() + offset;
            warn(
                report,
                id,
                text,
                at,
                CHARACTERS,
                "Non-ASCII characters".into(),
            )?;
            if mixed {
                warn(
                    report,
                    id,
                    text,
                    at,
                    CHARACTERS,
                    "Non-ASCII symbols in ASCII word".into(),
                )?;
            }
            if report.problems.len() >= 1000 {
                break;
            }
        }
        previous_ascii = ch.is_ascii();
    }
    Ok(())
}
