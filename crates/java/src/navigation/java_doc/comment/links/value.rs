//! Java constant expressions for Javadoc values and annotation references.
//! Javadoc can request a field initializer directly. A variable reference
//! always requires a constant variable, including the first reference in
//! an annotation. Neither path runs application code.
use super::{Doc, Field, Kind, Link, SymbolId};
mod numeric;
use crate::{Resolver, documentation::DocLibrary};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_syntax::{Lang, expression};
use tree_sitter::{Node, Tree};

#[derive(Debug)]
enum Value {
    Text(String),
    Type(String),
    Char(char),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Bool(bool),
}

impl Value {
    fn plain(&self) -> String {
        match self {
            Self::Text(s) => s.clone(),
            Self::Type(ty) => format!("PsiType:{ty}"),
            Self::Float(v) if v.is_infinite() => Self::Double(*v as f64).plain(),
            Self::Double(v) if v.is_infinite() => {
                if v.is_sign_negative() {
                    "-Infinity".into()
                } else {
                    "Infinity".into()
                }
            }
            Self::Float(v) => format!("{v:?}"),
            Self::Double(v) => format!("{v:?}"),
            Self::Char(c) => c.to_string(),
            Self::Int(n) => n.to_string(),
            Self::Long(n) => n.to_string(),
            Self::Bool(b) => b.to_string(),
        }
    }

    fn literal(text: &str) -> Option<Self> {
        if text.starts_with('"') {
            return Some(Self::Text(crate::java_string_literal(text)?));
        }
        if text.starts_with('\'') {
            return Some(Self::Char(crate::literal::java_character_literal(text)?));
        }
        if let Ok(value) = text.parse::<bool>() {
            return Some(Self::Bool(value));
        }
        let text = text.replace('_', "");
        if text.ends_with(['l', 'L']) {
            return rivo_syntax::long_literal(&text).map(Self::Long);
        }
        if let Ok(n) = text.parse::<i32>() {
            return Some(Self::Int(n));
        }
        if let Some(float) = text.strip_suffix(['f', 'F']) {
            return Some(Self::Float(float.parse().ok()?));
        }
        Some(Self::Double(
            text.trim_end_matches(['d', 'D']).parse().ok()?,
        ))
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
            (Self::Text(a), Self::Text(b)) if matches!(op, "==" | "!=") => (a == b) == (op == "=="),
            (Self::Bool(a), Self::Bool(b)) => match op {
                "&&" | "&" => a && b,
                "||" | "|" => a || b,
                "^" | "!=" => a != b,
                "==" => a == b,
                _ => return None,
            },
            (left, right) => return left.numeric(op, right),
        };
        Some(Self::Bool(boolean))
    }
}

type BinaryLiteral<'a> = dyn Fn(&str, &str) -> Result<Option<String>> + 'a;

#[derive(Clone, Copy)]
enum Input<'a, 'db> {
    Documentation {
        doc: Option<&'a Doc<'db>>,
        library: &'a dyn DocLibrary,
    },
    Source {
        file: u32,
        text: &'a str,
        tree: &'a Tree,
        binary: &'a BinaryLiteral<'a>,
    },
}

struct Evaluation<'a, 'db> {
    input: Input<'a, 'db>,
    project: &'a Project,
    budget: &'a Budget,
    resolver: Resolver<'db>,
    remaining: usize,
    visited: Vec<SymbolId>,
}

impl Resolver<'_> {
    /// Compute a variable's Java String constant. Enter through a reference
    /// so finality and the declared type are checked even on the first hop.
    /// Binary lookups use the caller's active compilation scope.
    pub fn string_constant(
        &self,
        variable: SymbolId,
        source: (u32, &str, &Tree),
        project: &Project,
        budget: &Budget,
        binary: impl Fn(&str, &str) -> Result<Option<String>>,
    ) -> Result<Option<String>> {
        let (file, text, tree) = source;
        let mut evaluation = Evaluation {
            input: Input::Source {
                file,
                text,
                tree,
                binary: &binary,
            },
            project,
            budget,
            resolver: Resolver::new(self.db),
            remaining: 256,
            visited: Vec::new(),
        };
        Ok(match evaluation.field(variable, 1)? {
            Some(Value::Text(value)) => Some(value),
            _ => None,
        })
    }

    /// Evaluate a source expression under Java constant variable rules.
    /// A non-final variable is never a constant even when initialized to
    /// a literal. Use the same classpath and recursion limits as annotations.
    pub fn integral_expression(
        &self,
        node: Node<'_>,
        source: (u32, &str, &Tree),
        project: &Project,
        budget: &Budget,
        binary: impl Fn(&str, &str) -> Result<Option<String>>,
    ) -> Result<Option<i64>> {
        let (file, text, tree) = source;
        budget.check()?;
        let mut evaluation = Evaluation {
            input: Input::Source {
                file,
                text,
                tree,
                binary: &binary,
            },
            project,
            budget,
            resolver: Resolver::new(self.db),
            remaining: 256,
            visited: Vec::new(),
        };
        Ok(evaluation
            .expr(file, text, node, 0)?
            .and_then(|v| v.integral()))
    }

    /// ValueDocTagInfo checks the initializer expression itself. References
    /// inside the initializer must still resolve to constant variables.
    pub fn doc_constant_initializer(
        &self,
        id: SymbolId,
        project: &Project,
        library: &dyn DocLibrary,
        budget: &Budget,
    ) -> Result<bool> {
        let mut evaluation = Evaluation {
            input: Input::Documentation { doc: None, library },
            project,
            budget,
            resolver: Resolver::new(self.db),
            remaining: 256,
            visited: Vec::new(),
        };
        Ok(evaluation.field(id, 0)?.is_some())
    }
}

impl Evaluation<'_, '_> {
    fn field(&mut self, id: SymbolId, depth: usize) -> Result<Option<Value>> {
        self.budget.check()?;
        if depth >= 32 || self.visited.contains(&id) || self.remaining == 0 {
            return Ok(None);
        }
        let symbol = self.resolver.db.symbol(id);
        let local = symbol.kind == Kind::Local && matches!(self.input, Input::Source { .. });
        if !local && !matches!(symbol.kind, Kind::Field | Kind::Constant) {
            return Ok(None);
        }
        if depth > 0 {
            let ty = self.resolver.type_name(id, &symbol.ty);
            // Only primitive or String constant variables participate in
            // another expression. The inspected field can itself be boxed.
            if !(symbol.kind == Kind::Constant || symbol.has_flag("final"))
                || !(rivo_syntax::java_primitive(&ty) || ty == "String")
            {
                return Ok(None);
            }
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
        let result = if let Input::Source {
            file, text, tree, ..
        } = self.input
            && id.file == file
        {
            self.initializer(id, text, tree, depth)?
        } else if let Input::Documentation { doc: Some(doc), .. } = self.input
            && id.file == doc.id.file
        {
            self.initializer(id, doc.text, doc.declaration_tree()?, depth)?
        } else if self.resolver.db.unit(id.file).binary_version.is_some() {
            if let Some(owner) = self.resolver.db.owner_type(id) {
                self.binary_field(&self.resolver.db.fqn(owner), &symbol.name)?
            } else {
                None
            }
        } else {
            let text = self.resolver.db.files[id.file as usize].checked_text(self.project)?;
            let tree = rivo_syntax::syntax_tree(Lang::Java, &text, self.budget)?;
            self.initializer(id, &text, &tree, depth)?
        };
        self.visited.pop();
        Ok(result)
    }

    fn binary_field(&self, owner: &str, field: &str) -> Result<Option<Value>> {
        match self.input {
            Input::Documentation { library, .. } => Ok(library
                .declaration(owner)?
                .and_then(|class| class.fields.get(field)?.as_deref().and_then(Value::literal))),
            Input::Source { binary, .. } => {
                Ok(binary(owner, field)?.as_deref().and_then(Value::literal))
            }
        }
    }

    fn initializer(
        &mut self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        depth: usize,
    ) -> Result<Option<Value>> {
        let span = self.resolver.db.symbol(id).at;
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
            // ConstantExpressionVisitor returns the operand type. The
            // Javadoc provider renders PsiType using its presentable name.
            "class_literal" => node.named_child(0).map(|ty| {
                let name = &text[ty.byte_range()];
                let simple = name.rsplit('.').next().unwrap_or(name);
                Value::Type(simple.split_whitespace().collect())
            }),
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
                let Some(reference) = self.resolver.db.reference_at(file, at) else {
                    return Ok(None);
                };
                let Some(definition) = self.resolver.definition(reference) else {
                    // The local snapshot may have no ABI for this owner.
                    // The documentation catalog still provides compiled
                    // ConstantValue attributes without evaluating bytecode.
                    if let Input::Documentation { library, .. } = self.input
                        && let Some(owner) = node.child_by_field_name("object")
                        && let Some(class) =
                            library.qualify(self.resolver.db.unit(file), &text[owner.byte_range()])
                        && self.resolver.db.types_named(&class).is_empty()
                    {
                        return self
                            .binary_field(&class, &self.resolver.db.reference(reference).name);
                    }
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
            "unary_expression" => {
                let (Some(op), Some(arg)) = (
                    node.child_by_field_name("operator"),
                    node.child_by_field_name("operand"),
                ) else {
                    return Ok(None);
                };
                self.expr(file, text, arg, depth + 1)?
                    .and_then(|v| v.prefix(op.kind()))
            }
            "cast_expression" => {
                let (Some(ty), Some(arg)) = (
                    node.child_by_field_name("type"),
                    node.child_by_field_name("value"),
                ) else {
                    return Ok(None);
                };
                self.expr(file, text, arg, depth + 1)?
                    .and_then(|v| v.cast(&text[ty.byte_range()]))
            }
            "ternary_expression" => {
                let (Some(cond), Some(yes), Some(no)) = (
                    node.child_by_field_name("condition"),
                    node.child_by_field_name("consequence"),
                    node.child_by_field_name("alternative"),
                ) else {
                    return Ok(None);
                };
                let Some(Value::Bool(test)) = self.expr(file, text, cond, depth + 1)? else {
                    return Ok(None);
                };
                let Some(yes) = self.expr(file, text, yes, depth + 1)? else {
                    return Ok(None);
                };
                let Some(no) = self.expr(file, text, no, depth + 1)? else {
                    return Ok(None);
                };
                Some(if test { yes } else { no })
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
        input: Input::Documentation {
            doc: Some(d),
            library: d.library,
        },
        project: d.project,
        budget: d.budget,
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
