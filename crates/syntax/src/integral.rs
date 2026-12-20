//! Java integral constant facts used for assignment conversion (JLS 5.2).
//! Restrict work to a small tree of literals. Resolving named constants
//! requires a source snapshot and lives in the Java resolver.
use serde::{Deserialize, Serialize};
use tree_sitter::Node;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Integral {
    Byte(i8),
    Short(i16),
    Char(u16),
    Int(i32),
}

impl Integral {
    pub fn name(self) -> &'static str {
        match self {
            Self::Byte(_) => "byte",
            Self::Short(_) => "short",
            Self::Char(_) => "char",
            Self::Int(_) => "int",
        }
    }
    pub fn value(self) -> i32 {
        match self {
            Self::Byte(n) => i32::from(n),
            Self::Short(n) => i32::from(n),
            Self::Char(n) => i32::from(n),
            Self::Int(n) => n,
        }
    }
}

fn character(s: &str) -> Option<u16> {
    let inner = s.strip_prefix('\'')?.strip_suffix('\'')?;
    if let Some(escape) = inner.strip_prefix('\\') {
        return Some(match escape {
            "n" => 10,
            "r" => 13,
            "t" => 9,
            "b" => 8,
            "f" => 12,
            "s" => 32,
            "\\" => 92,
            "'" => 39,
            "\"" => 34,
            e if e.starts_with('u') => {
                let hex = e.trim_start_matches('u');
                if hex.len() != 4 {
                    return None;
                }
                u16::from_str_radix(hex, 16).ok()?
            }
            e if e.len() <= 3 => u8::from_str_radix(e, 8).ok()?.into(),
            _ => return None,
        });
    }
    let mut units = inner.encode_utf16();
    let ch = units.next()?;
    units.next().is_none().then_some(ch)
}

/// Parse the token of a Java long literal. The sign bit participates in
/// non-decimal representations. A leading minus is a separate node.
pub fn long_literal(text: &str) -> Option<i64> {
    let digits = text.strip_suffix(['l', 'L'])?;
    let normalized = digits.contains('_').then(|| digits.replace('_', ""));
    let digits = normalized.as_deref().unwrap_or(digits);
    if let Some(hex) = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        Some(u64::from_str_radix(hex, 16).ok()? as i64)
    } else if let Some(bin) = digits
        .strip_prefix("0b")
        .or_else(|| digits.strip_prefix("0B"))
    {
        Some(u64::from_str_radix(bin, 2).ok()? as i64)
    } else if digits.starts_with('0') && digits.len() > 1 {
        Some(u64::from_str_radix(digits, 8).ok()? as i64)
    } else {
        digits.parse().ok()
    }
}

fn number(text: &str, radix: u32) -> Option<Integral> {
    let raw = if matches!(radix, 2 | 16) {
        text.get(2..)?
    } else {
        text
    };
    let digits = raw.contains('_').then(|| raw.replace('_', ""));
    let raw = digits.as_deref().unwrap_or(raw);
    // Hexadecimal, binary and octal literals can use the sign bit.
    let n = if radix == 10 {
        raw.parse::<i32>().ok()?
    } else {
        u32::from_str_radix(raw, radix).ok()? as i32
    };
    Some(Integral::Int(n))
}

pub(crate) fn evaluate(node: Node<'_>, source: &str) -> Option<Integral> {
    if node.end_byte() - node.start_byte() > 4096 {
        return None;
    }
    evaluate_inner(node, source, 0, &mut 128)
}

fn evaluate_inner(n: Node<'_>, src: &str, depth: usize, remaining: &mut usize) -> Option<Integral> {
    if depth >= 24 || *remaining == 0 {
        return None;
    }
    *remaining -= 1;
    let raw = &src[n.byte_range()];
    let mut operand =
        |field| evaluate_inner(n.child_by_field_name(field)?, src, depth + 1, remaining);
    Some(match n.kind() {
        "character_literal" => Integral::Char(character(raw)?),
        "decimal_integer_literal" => number(raw, 10)?,
        "binary_integer_literal" => number(raw, 2)?,
        "octal_integer_literal" => number(raw, 8)?,
        "hex_integer_literal" => number(raw, 16)?,
        "parenthesized_expression" => {
            let child = n
                .named_children(&mut n.walk())
                .find(|k| !matches!(k.kind(), "line_comment" | "block_comment"))?;
            evaluate_inner(child, src, depth + 1, remaining)?
        }
        "cast_expression" => {
            let value = operand("value")?.value();
            match &src[n.child_by_field_name("type")?.byte_range()] {
                "byte" => Integral::Byte(value as i8),
                "short" => Integral::Short(value as i16),
                "char" => Integral::Char(value as u16),
                "int" => Integral::Int(value),
                _ => return None,
            }
        }
        "unary_expression" | "binary_expression" => {
            let op = crate::Operator::for_node(n)?;
            let unary = op.promotion() == crate::Promotion::Unary;
            if op.promotion() == crate::Promotion::Boolean {
                return None;
            }
            let a = operand(if unary { "operand" } else { "left" })?.value();
            let b = if unary { 0 } else { operand("right")?.value() };
            Integral::Int(op.int_result(a, b)?)
        }
        _ => return None,
    })
}
