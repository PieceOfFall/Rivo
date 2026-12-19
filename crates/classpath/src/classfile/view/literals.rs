//! Values stored in the constant pool. Never evaluate a field initializer.
//! Java strings use modified UTF-8, encoding UTF-16 surrogates separately.
use super::{Constant, Details};
use std::fmt::{Debug, LowerExp, Write};

impl Constant {
    fn bits(self) -> u32 {
        (u32::from(self.first) << 16) | u32::from(self.second)
    }
}

impl Details<'_> {
    /// StubBuildingVisitor writes non-finite constants as division
    /// expressions. The compiled PSI evaluator only visits a literal or
    /// a prefix and its operand when evaluating an initializer directly.
    pub(crate) fn non_finite(&self, index: usize, descriptor: &str) -> Option<f64> {
        if !matches!(descriptor, "D" | "F") {
            return None;
        }
            let bits = self.pool.get(index)?.bits();
            let value = if descriptor == "D" {
                f64::from_bits(
                    (u64::from(bits) << 32) | u64::from(self.pool.get(index + 1)?.bits()))
            } else {
                f32::from_bits(bits) as f64
            };
        (!value.is_finite()).then_some(value)
    }

    /// Quick docs still show the constant variable's value.
    pub(crate) fn doc_literal(&self, index: usize, descriptor: &str) -> Option<String> {
        if let Some(value) = self.non_finite(index, descriptor) {
            return Some(
                    if value.is_nan() {
                        "NaN"
                    } else if value.is_sign_negative() {
                        "-Infinity"
                    } else {
                        "Infinity"
                    }
                    .to_owned());
            }
        self.field_value(index, descriptor)
    }

    pub(crate) fn field_value(&self, index: usize, descriptor: &str) -> Option<String> {
        if descriptor == "Ljava/lang/String;" {
            let c = self.pool.get(index)?;
            if c.tag != 8 {
                return None;
            }
            return self.literal(c.first as usize, b's');
        }
        if descriptor.len() != 1 {
            return None;
        }
        self.literal(index, descriptor.as_bytes()[0])
    }

    pub(in crate::classfile) fn literal(&self, index: usize, ty: u8) -> Option<String> {
        if ty == b's' {
            let mut result = String::from("\"");
            if let Some(s) = self.names.get(index).copied().flatten() {
                for ch in s.encode_utf16() {
                    escape(&mut result, ch, '"');
                }
            } else {
                let mut bytes = *self.modified.get(&index)?;
                while !bytes.is_empty() {
                    escape(&mut result, unit(&mut bytes)?, '"');
                }
            }
            result.push('"');
            return Some(result);
        }
        let c = *self.pool.get(index)?;
        let bits = c.bits();
        let wide = || Some((u64::from(bits) << 32) | u64::from(self.pool.get(index + 1)?.bits()));
        match (ty, c.tag) {
            (b'B' | b'S' | b'I', 3) => Some((bits as i32).to_string()),
            (b'Z', 3) => self.boolean(index).map(|b| b.to_string()),
            (b'C', 3) => {
                let mut text = "'".to_string();
                escape(&mut text, u16::try_from(bits).ok()?, '\'');
                text.push('\'');
                Some(text)
            }
            (b'J', 5) => Some(format!("{}L", wide()? as i64)),
            (b'F', 4) => Some(floating(f32::from_bits(bits), true)),
            (b'D', 6) => Some(floating(f64::from_bits(wide()?), false)),
            _ => None,
        }
    }
}

// Decode a single modified UTF-8 code unit (JVMS 4.4.7). Retain lone
// surrogates and represent them as escapes in the Java declaration.
fn unit(bytes: &mut &[u8]) -> Option<u16> {
    let (&first, tail) = bytes.split_first()?;
    let next = |i: usize| {
        tail.get(i)
            .filter(|b| **b & 0xc0 == 0x80)
            .map(|b| u16::from(*b & 63))
    };
    let (n, ch) = match first {
        1..=127 => (0, u16::from(first)),
        0xc0 if next(0) == Some(0) => (1, 0),
        0xc2..=0xdf => (1, (u16::from(first & 31) << 6) | next(0)?),
        0xe0..=0xef => {
            let value = (u16::from(first & 15) << 12) | (next(0)? << 6) | next(1)?;
            if value < 0x800 {
                return None;
            }
            (2, value)
        }
        _ => return None,
    };
    *bytes = &tail[n..];
    Some(ch)
}

fn escape(text: &mut String, unit: u16, quote: char) {
    match char::from_u32(u32::from(unit)) {
        Some('\u{8}') => text.push_str("\\b"),
        Some('\t') => text.push_str("\\t"),
        Some('\n') => text.push_str("\\n"),
        Some('\u{c}') => text.push_str("\\f"),
        Some('\r') => text.push_str("\\r"),
        Some(c) if c == quote || c == '\\' => {
            text.push('\\');
            text.push(c)
        }
        Some(c) if !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}') => text.push(c),
        _ => write!(text, "\\u{unit:04X}").unwrap(),
    }
}

fn floating<T: Debug + LowerExp + Into<f64> + Copy>(number: T, single: bool) -> String {
    let value = number.into();
    if value.is_nan() {
        return if single { "0.0f / 0.0f" } else { "0.0d / 0.0" }.into();
    }
    if value.is_infinite() {
        let sign = if value.is_sign_negative() { "-" } else { "" };
        let ratio = if single { "1.0f / 0.0f" } else { "1.0 / 0.0" };
        return format!("{sign}{ratio}");
    }
    let mut text = if value != 0.0 && !(0.001..1e7).contains(&value.abs()) {
        let s = format!("{number:e}");
        if let Some((base, exp)) = s.split_once('e') {
            let fraction = if base.contains('.') { "" } else { ".0" };
            format!("{base}{fraction}E{exp}")
        } else {
            s
        }
    } else {
        format!("{number:?}")
    };
    if single {
        text.push('f')
    }
    text
}
