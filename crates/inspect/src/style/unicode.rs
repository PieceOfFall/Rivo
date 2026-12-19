//! Mirrors IDEA's `UnnecessaryUnicodeEscapeInspection`: flags `\uXXXX` escapes
//! anywhere in a UTF-8 Java source file that represent ordinary printable characters
//! (excluding control chars other than `\n`/`\t`, non-ASCII space separators, format/
//! private-use/surrogate/line/paragraph-separator chars, `\uFFFD`, and combining marks).
use super::warn;
use crate::Collector;
use anyhow::Result;
use tree_sitter::Node;

pub(crate) const RULE: &str = "UnnecessaryUnicodeEscape";

pub(crate) fn check_file(report: &mut Collector<'_>, root: Node<'_>, text: &str) -> Result<()> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        if bytes[i] == b'\\' {
            // An odd number of preceding backslashes means this backslash is itself escaped.
            let mut is_escape = true;
            let mut prev = i;
            while prev > 0 && bytes[prev - 1] == b'\\' {
                is_escape = !is_escape;
                prev -= 1;
            }
            if is_escape && let Some(hex_start) = detect_unicode_escape(bytes, i) {
                let escape_end = hex_start + 4;
                if let Ok(code) = u16::from_str_radix(&text[hex_start..escape_end], 16)
                    && is_unnecessary_code_unit(code, bytes, escape_end)
                    && let Some(ch) = char::from_u32(code as u32)
                {
                    if report.problems.len() >= 1000 {
                        break;
                    }
                    let raw = &text[i..escape_end];
                    let desc = if ch == '\n' {
                        format!(
                            "Unicode escape sequence '{raw}' can be replaced with a line feed character"
                        )
                    } else if ch == '\t' {
                        format!("Unicode escape sequence '{raw}' can be replaced with '\\t'")
                    } else {
                        format!("Unicode escape sequence '{raw}' can be replaced with '{ch}'")
                    };
                    warn(report, root, text, i, RULE, desc)?;
                }
                i = escape_end;
                continue;
            }
        }
        i += 1;
    }
    Ok(())
}

fn detect_unicode_escape(bytes: &[u8], offset: usize) -> Option<usize> {
    let mut j = offset + 1;
    while j < bytes.len() && bytes[j] == b'u' {
        j += 1;
    }
    if j == offset + 1 || j + 4 > bytes.len() {
        return None;
    }
    if bytes[j..j + 4].iter().all(|b| b.is_ascii_hexdigit()) {
        Some(j)
    } else {
        None
    }
}

/// Mirrors `UnnecessaryUnicodeEscapeInspection.UnnecessaryUnicodeEscapeVisitor.visitFile`.
fn is_unnecessary_code_unit(code: u16, bytes: &[u8], escape_end: usize) -> bool {
    if code == 0xFFFD {
        return false;
    }
    if code == b'\\' as u16 && detect_unicode_escape(bytes, escape_end - 1).is_some() {
        return false;
    }
    // Surrogates (0xD800..=0xDFFF) and Private Use Area (0xE000..=0xF8FF).
    if (0xD800..=0xF8FF).contains(&code) {
        return false;
    }
    let Some(ch) = char::from_u32(code as u32) else {
        return false;
    };
    // Control characters (Category Cc = 15): only '\n' and '\t' are allowed.
    if ch.is_control() && ch != '\n' && ch != '\t' {
        return false;
    }
    // Line separator (U+2028) & Paragraph separator (U+2029) & non-ASCII Space separators (Zs).
    if matches!(
        code,
        0x00A0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000
    ) {
        return false;
    }
    // Format characters (Category Cf = 16): soft hyphen, zero-width/bidi controls, BOM, etc.
    if matches!(
        code,
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
    ) {
        return false;
    }
    // Combining marks blocks explicitly excluded by IDEA:
    // COMBINING_DIACRITICAL_MARKS, _EXTENDED, _SUPPLEMENT, COMBINING_HALF_MARKS,
    // COMBINING_MARKS_FOR_SYMBOLS.
    if matches!(
        code,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    ) {
        return false;
    }
    // Non-characters U+FDD0..=U+FDEF, U+FFFE..=U+FFFF.
    if matches!(code, 0xFDD0..=0xFDEF | 0xFFFE..=0xFFFF) {
        return false;
    }
    true
}
