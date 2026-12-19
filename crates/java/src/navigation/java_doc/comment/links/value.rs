//! Evaluate Javadoc value tags without executing Java. The expression
//! being evaluated is the field's initializer. Only references *inside*
//! it need to name constant variables.
use super::{Doc, Field, Kind, Link, SymbolId};
use crate::Resolver;
use anyhow::Result;
use rivo_syntax::{Lang, expression};
use tree_sitter::{Node, Tree};

#[derive(Debug)]
enum Value {
    Text(String),
    Char(char),
    Int(i32),
    Long(i64),
    Real(String),
    Bool(bool),
}

impl Value {
    fn plain(&self) -> String {
        match self {
            Self::Text(s) | Self::Real(s) => s.clone(),
            Self::Char(c) => c.to_string(),
            Self::Int(n) => n.to_string(),
            Self::Long(n) => n.to_string(),
            Self::Bool(b) => b.to_string(),
        }
    }

    fn literal(text: &str) -> Option<Self> {
        if text.starts_with('"') {
            return Some(Self::Text(unquote(text, '"')?));
        }
        if text.starts_with('\'') {
            let chars = unquote(text, '\'')?;
            if chars.encode_utf16().count() != 1 {
                return None;
            }
            return Some(Self::Char(chars.chars().next()?));
        }
        if let Ok(value) = text.parse::<bool>() {
            return Some(Self::Bool(value));
        }
        let text = text.replace('_', "");
        if let Some(digits) = text.strip_suffix(['l', 'L']) {
            let value = if let Some(hex) = digits
                .strip_prefix("0x")
                .or_else(|| digits.strip_prefix("0X"))
            {
                u64::from_str_radix(hex, 16).ok()? as i64
            } else if let Some(bin) = digits
                .strip_prefix("0b")
                .or_else(|| digits.strip_prefix("0B"))
            {
                u64::from_str_radix(bin, 2).ok()? as i64
            } else if digits.starts_with('0') && digits.len() > 1 {
                u64::from_str_radix(digits, 8).ok()? as i64
            } else {
                digits.parse().ok()?
            };
            return Some(Self::Long(value));
        }
        if let Ok(n) = text.parse::<i32>() {
            return Some(Self::Int(n));
        }
        if let Some(float) = text.strip_suffix(['f', 'F']) {
            return Some(Self::Real(format!("{:?}", float.parse::<f32>().ok()?)));
        }
        let value = text.trim_end_matches(['d', 'D']).parse::<f64>().ok()?;
        Some(Self::Real(if value.is_infinite() {
            if value.is_sign_negative() {
                "-Infinity"
            } else {
                "Infinity"
            }
            .into()
        } else {
            format!("{value:?}")
        }))
    }

    fn display(&self, spec: Option<&str>) -> Option<String> {
        let Some(spec) = spec else {
            return Some(if let Self::Text(s) = self {
                format!("\"{s}\"")
            } else {
                self.plain()
            });
        };
        let body = spec.strip_prefix('%')?;
        let conversion = body.chars().last()?;
        if !conversion.is_ascii_alphabetic() {
            return None;
        }
        let width = &body[..body.len() - 1];
        let pad = width.starts_with('0');
        let width = if width.is_empty() {
            0
        } else {
            width.parse::<usize>().ok()?
        };
        if width > 4096 {
            return None;
        }
        let formatted = match (conversion, self) {
            ('s', _) => self.plain(),
            ('S', _) => self.plain().to_uppercase(),
            ('d', Self::Int(_) | Self::Long(_)) => self.plain(),
            ('x', Self::Int(n)) => format!("{n:x}"),
            ('X', Self::Int(n)) => format!("{n:X}"),
            ('x', Self::Long(n)) => format!("{n:x}"),
            ('X', Self::Long(n)) => format!("{n:X}"),
            ('o', Self::Int(n)) => format!("{n:o}"),
            ('o', Self::Long(n)) => format!("{n:o}"),
            ('c', Self::Char(c)) => c.to_string(),
            ('c', Self::Int(n)) => char::from_u32(*n as u32)?.to_string(),
            _ => return None,
        };
        if pad && let Some(magnitude) = formatted.strip_prefix('-') {
            return Some(format!(
                "-{magnitude:0>digits$}",
                digits = width.saturating_sub(1)
            ));
        }
        Some(if pad {
            format!("{formatted:0>width$}")
        } else {
            format!("{formatted:>width$}")
        })
    }

    fn binary(self, op: &str, right: Self) -> Option<Self> {
        if op == "+" && (matches!(self, Self::Text(_)) || matches!(right, Self::Text(_))) {
            let mut left = self.plain();
            left.push_str(&right.plain());
            return (left.len() <= 65536).then_some(Self::Text(left));
        }
        let boolean = match (self, right) {
            (Self::Int(a), Self::Int(b)) => match op {
                "<" => a < b,
                "<=" => a <= b,
                ">" => a > b,
                ">=" => a >= b,
                "==" => a == b,
                "!=" => a != b,
                _ => return None,
            },
            (Self::Bool(a), Self::Bool(b)) => match op {
                "&&" | "&" => a && b,
                "||" | "|" => a || b,
                "^" | "!=" => a != b,
                "==" => a == b,
                _ => return None,
            },
            _ => return None,
        };
        Some(Self::Bool(boolean))
    }
}

fn unquote(text: &str, delimiter: char) -> Option<String> {
    let body = text.strip_prefix(delimiter)?.strip_suffix(delimiter)?;
    if body.starts_with("\"\"") && body.contains('\n') {
        return None;
    }
    let mut utf16 = Vec::new();
    let mut chars = body.encode_utf16().peekable();
    while let Some(unit) = chars.next() {
        if unit != 92 {
            utf16.push(unit);
            continue;
        }
        let code = char::from_u32(u32::from(chars.next()?))?;
        utf16.push(match code {
            'b' => 8,
            't' => 9,
            'n' => 10,
            'f' => 12,
            'r' => 13,
            's' => 32,
            '\'' | '"' | '\\' => code as u16,
            'u' => {
                while chars.next_if_eq(&(b'u' as u16)).is_some() {}
                let mut value = 0;
                for _ in 0..4 {
                    value =
                        value * 16 + char::from_u32(u32::from(chars.next()?))?.to_digit(16)? as u16;
                }
                value
            }
            '0'..='7' => {
                let mut value = code as u16 - 48;
                for _ in 0..if value <= 3 { 2 } else { 1 } {
                    let Some(n) = chars.next_if(|u| (48..=55).contains(u)) else {
                        break;
                    };
                    value = value * 8 + n - 48;
                }
                value
            }
            _ => return None,
        });
    }
    String::from_utf16(&utf16).ok()
}

struct Evaluation<'a, 'db> {
    doc: &'a Doc<'db>,
    resolver: Resolver<'db>,
    remaining: usize,
    visited: Vec<SymbolId>,
}

impl Evaluation<'_, '_> {
    fn field(&mut self, id: SymbolId, depth: usize) -> Result<Option<Value>> {
        self.doc.budget.check()?;
        if depth >= 32 || self.visited.contains(&id) || self.remaining == 0 {
            return Ok(None);
        }
        let symbol = self.doc.db.symbol(id);
        if !matches!(symbol.kind, Kind::Field | Kind::Constant) {
            return Ok(None);
        }
        if depth > 0 && !(symbol.kind == Kind::Constant || symbol.has_flag("final")) {
            return Ok(None);
        }
        if let Some(n) = self.resolver.constant_int(id.file, &symbol.value) {
            let value = if symbol.ty == "char" {
                char::from_u32(n as u32).map(Value::Char)
            } else {
                Some(Value::Int(n))
            };
            return Ok(value);
        }
        self.visited.push(id);
        let result = if id.file == self.doc.id.file {
            self.initializer(id, self.doc.text, self.doc.declaration_tree()?, depth)?
        } else {
            let text = self.doc.db.files[id.file as usize].checked_text(self.doc.project)?;
            let tree = rivo_syntax::syntax_tree(Lang::Java, &text, self.doc.budget)?;
            self.initializer(id, &text, &tree, depth)?
        };
        self.visited.pop();
        Ok(result)
    }

    fn initializer(
        &mut self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        depth: usize,
    ) -> Result<Option<Value>> {
        let span = self.doc.db.symbol(id).at;
        let Some(node) = tree
            .root_node()
            .named_descendant_for_byte_range(span.start as usize, span.end as usize)
            .and_then(|n| n.parent())
            .filter(|n| n.kind() == "variable_declarator")
            .and_then(|decl| decl.child_by_field_name("value"))
            .filter(|n| !n.has_error() && n.byte_range().len() <= 65536)
        else {
            return Ok(None);
        };
        self.expr(id.file, text, node, depth + 1)
    }

    fn expr(
        &mut self,
        file: u32,
        text: &str,
        node: Node<'_>,
        depth: usize,
    ) -> Result<Option<Value>> {
        if depth >= 32 || self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        let raw = &text[node.byte_range()];
        let value = match node.kind() {
            "true"
            | "false"
            | "string_literal"
            | "character_literal"
            | "decimal_floating_point_literal" => Value::literal(raw),
            "identifier" | "field_access" => {
                let at = node
                    .child_by_field_name("field")
                    .unwrap_or(node)
                    .start_byte() as u32;
                let Some(reference) = self.doc.db.reference_at(file, at) else {
                    return Ok(None);
                };
                let Some(definition) = self.resolver.definition(reference) else {
                    return Ok(None);
                };
                if definition.parameter.is_some() {
                    return Ok(None);
                }
                return self.field(definition.symbol, depth + 1);
            }
            "parenthesized_expression" => {
                let Some(inner) = node.named_child(0) else {
                    return Ok(None);
                };
                return self.expr(file, text, inner, depth + 1);
            }
            _ if let Some(n) = self
                .resolver
                .constant_int(file, &expression(Lang::Java, text, Some(node))) =>
            {
                Some(Value::Int(n))
            }
            "binary_expression" => {
                let (Some(left), Some(right), Some(op)) = (
                    node.child_by_field_name("left"),
                    node.child_by_field_name("right"),
                    node.child_by_field_name("operator"),
                ) else {
                    return Ok(None);
                };
                let Some(a) = self.expr(file, text, left, depth + 1)? else {
                    return Ok(None);
                };
                let Some(b) = self.expr(file, text, right, depth + 1)? else {
                    return Ok(None);
                };
                a.binary(op.kind(), b)
            }
            "decimal_integer_literal"
            | "hex_integer_literal"
            | "binary_integer_literal"
            | "octal_integer_literal" => Value::literal(raw),
            _ => None,
        };
        Ok(value)
    }
}

pub(in super::super) fn render(d: &Doc<'_>, text: &str) -> Result<Option<String>> {
    let (spec, reference) = if text.starts_with('%') {
        let (spec, tail) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        (Some(spec), tail.trim())
    } else {
        (None, text)
    };
    let mut evaluation = Evaluation {
        doc: d,
        resolver: Resolver::new(d.db),
        remaining: 256,
        visited: Vec::new(),
    };
    if reference.is_empty() {
        return Ok(evaluation.field(d.id, 0)?.and_then(|v| v.display(spec)));
    }
    let shorthand;
    let target = if reference.contains('#') {
        reference
    } else {
        shorthand = format!("#{reference}");
        &shorthand
    };
    let Some(link) = Link::parse(target).filter(|l| l.label.is_none()) else {
        return Ok(None);
    };
    let Some(target) = d.find_doc_target(link)? else {
        return Ok(None);
    };
    let (value, local) = match target.field {
        Some(Field::Source(id)) => (evaluation.field(id, 0)?, id == d.id),
        Some(Field::Binary(literal)) => (literal.as_deref().and_then(Value::literal), false),
        None => return Ok(None),
    };
    let Some(value) = value.and_then(|v| v.display(spec)) else {
        return Ok(None);
    };
    Ok(Some(if local {
        value
    } else {
        format!("[{value}](psi_element://{})", target.href)
    }))
}
