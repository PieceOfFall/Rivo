//! Locate delimiters through the syntax tree, including nested calls and generic types.
use super::{Analysis, sites::Site};
use crate::Stop;
use anyhow::{Result, ensure};
use rivo_syntax::{Kind, Lang};
use std::ops::Range;
use tree_sitter::Node;

pub(super) struct List {
    pub range: Range<usize>,
    pub parts: Vec<Range<usize>>,
    pub declaration: bool,
}

impl Analysis<'_> {
    pub fn list(&mut self, file: u32, source: &str, root: Node<'_>, site: &Site) -> Result<List> {
        let path = self.resolver.db.path(file);
        let unsupported = || {
            Stop::new("unsupported_list","Expected an ordinary Java parameter or argument list without varargs or receiver declarations.").at(path,site.at)
        };
        let name = site.at.range();
        let parent = root
            .descendant_for_byte_range(name.start, name.end)
            .and_then(|n| n.parent())
            .ok_or_else(unsupported)?;
        let kotlin = self.resolver.db.unit(file).lang == Lang::Kotlin;
        let node = if kotlin {
            let call = if parent.kind() == "navigation_expression" {
                parent.parent().ok_or_else(unsupported)?
            } else {
                parent
            };
            if call.kind() != "call_expression"
                || call.parent().is_some_and(|p| {
                    p.kind() == "call_expression"
                        && p.named_children(&mut p.walk())
                            .any(|n| n.kind() == "annotated_lambda")
                })
            {
                return Err(unsupported().into());
            }
            call.named_children(&mut call.walk())
                .find(|n| n.kind() == "value_arguments")
        } else {
            let field = if site.declaration {
                "parameters"
            } else {
                "arguments"
            };
            parent
                .child_by_field_name("name")
                .filter(|n| n.byte_range() == name)
                .and_then(|_| parent.child_by_field_name(field))
        }
        .ok_or_else(unsupported)?;
        let range = node.start_byte() + 1..node.end_byte() - 1;
        let mut start = range.start;
        let mut parts = Vec::new();
        let mut items = Vec::new();
        let mut has_comment = false;
        for child in node.children(&mut node.walk()) {
            match child.kind() {
                "(" => continue,
                "," | ")" => {
                    let text = &source[start..child.start_byte()];
                    if !text.trim().is_empty() {
                        let index = parts.len();
                        let Some(&position) = self.layout.positions.get(index) else {
                            return Err(unsupported().into());
                        };
                        if has_comment && position.is_none() {
                            return Err(Stop::new(
                                "argument_comment",
                                "Removing this item would lose a comment. Move the comment first.",
                            )
                            .at(path, site.at)
                            .into());
                        }
                        parts.push(
                            start + (text.len() - text.trim_start().len())
                                ..start + text.trim_end().len(),
                        );
                    }
                    start = child.end_byte();
                    has_comment = false;
                }
                "line_comment" => {
                    return Err(Stop::new(
                        "argument_comment",
                        "Move the trailing line comment outside the list before reordering.",
                    )
                    .at(path, site.at)
                    .into());
                }
                "block_comment" | "multiline_comment" => has_comment = true,
                "value_argument" if kotlin => {
                    if child.named_child_count() != 1 {
                        return Err(unsupported().into());
                    }
                    items.push(child.named_child(0).ok_or_else(unsupported)?);
                }
                _ if child.is_named() => {
                    if site.declaration && child.kind() != "formal_parameter" {
                        return Err(unsupported().into());
                    }
                    items.push(child);
                }
                _ => return Err(unsupported().into()),
            }
        }
        if parts.len() != self.layout.positions.len() || items.len() != parts.len() {
            return Err(unsupported().into());
        }
        for (index, item) in items.into_iter().enumerate() {
            let param = &self.resolver.db.symbol(site.method).params[index];
            if site.declaration {
                ensure!(
                    item.byte_range().contains(&(param.at.start as usize)),
                    "Parameter and source coordinates disagree"
                );
            } else if self.layout.needs_pure_argument(index)
                && !self.safe_value(file, item, &param.ty, source)
            {
                return Err(Stop::new("argument_evaluation",format!("Extract argument {} into a typed local first. Its evaluation could change.",index+1)).at(path,site.at).into());
            }
        }
        Ok(List {
            range,
            parts,
            declaration: site.declaration,
        })
    }

    fn safe_value(&mut self, file: u32, mut node: Node<'_>, parameter: &str, source: &str) -> bool {
        for _ in 0..32 {
            if node.kind() != "parenthesized_expression" {
                break;
            }
            let Some(inner) = node.named_child(0) else {
                return false;
            };
            node = inner;
        }
        match node.kind() {
            "string_literal" if self.resolver.db.unit(file).lang == Lang::Kotlin => {
                !source[node.byte_range()].contains('$')
            }
            "number_literal"
            | "boolean_literal"
            | "real_literal"
            | "decimal_integer_literal"
            | "hex_integer_literal"
            | "binary_integer_literal"
            | "octal_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "true"
            | "false"
            | "string_literal"
            | "character_literal"
            | "null_literal"
            | "this" => true,
            "identifier" => {
                let db = self.resolver.db;
                let Some(id) = db.reference_at(file, node.start_byte() as u32) else {
                    return false;
                };
                let Some(def) = self.resolver.definition(id) else {
                    return false;
                };
                let value = db.symbol(def.symbol);
                let ty = if let Some(index) = def.parameter {
                    &value.params[index as usize].ty
                } else if value.kind == Kind::Local {
                    &value.ty
                } else {
                    return false;
                };
                // Removing a conversion from a nullable wrapper to a primitive
                // could suppress a NullPointerException.
                let primitive = |name: &str| {
                    matches!(
                        name,
                        "byte" | "short" | "int" | "long" | "float" | "double" | "boolean" | "char"
                    )
                };
                !primitive(parameter)
                    || primitive(ty)
                    || db.unit(file).lang == Lang::Kotlin
                        && matches!(
                            ty.as_str(),
                            "Byte"
                                | "Short"
                                | "Int"
                                | "Long"
                                | "Float"
                                | "Double"
                                | "Boolean"
                                | "Char"
                        )
            }
            _ => false,
        }
    }
}
