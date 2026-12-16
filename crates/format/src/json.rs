use crate::style::Style;
use anyhow::{Result, ensure};

/// Keep the original key order and lexical forms (including duplicate keys,
/// number precision and string escapes). Only replace external whitespace.
pub(super) fn format(src: &str, style: &Style) -> Result<String> {
    let _: serde_json::Value = serde_json::from_str(src)?;
    let mut result = String::with_capacity(src.len());
    let mut quote = false;
    let mut escape = false;
    let mut depth = 0usize;
    let mut after = None;
    for c in src.chars() {
        if quote {
            result.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                quote = false;
            }
            continue;
        }
        if c.is_whitespace() {
            continue;
        }
        let close = matches!(c, '}' | ']');
        if close {
            depth = depth.saturating_sub(1);
        }
        let open = matches!(after, Some('{' | '['));
        if (open && !close) || (close && !open) || after == Some(',') {
            result.push_str(style.eol);
            for _ in 0..depth {
                result.push_str(&style.indent);
            }
        } else if after == Some(':') {
            result.push(' ');
        }
        if c == '"' {
            quote = true;
        }
        result.push(c);
        if matches!(c, '{' | '[') {
            depth += 1;
        }
        after = Some(c);
        ensure!(
            result.len() <= 16 * 1024 * 1024,
            "Formatted JSON is too large"
        );
    }
    if style.trailing {
        result.push_str(style.eol);
    }
    Ok(result)
}
