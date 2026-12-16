//! Classify only resolved method locals and parameters. Mutating an element or
//! field of a captured object does not assign the variable holding its reference.
use super::Selection;
use crate::Stop;
use anyhow::Result;
use rivo_java::{Definition, RefId, Resolver};
use rivo_syntax::{Expr, Kind, Span, UseKind};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Serialize)]
pub(super) struct Variable {
    #[serde(skip)]
    pub def: Definition,
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(super) enum Output {
    Declaration(Variable),
    Assignment(Variable),
    Return {
        #[serde(rename = "type")]
        ty: String,
    },
    Void {
        #[serde(rename = "type")]
        ty: &'static str,
    },
}

impl Output {
    pub fn ty(&self) -> &str {
        match self {
            Self::Declaration(v) | Self::Assignment(v) => &v.ty,
            Self::Return { ty } => ty,
            Self::Void { ty } => ty,
        }
    }
}

pub(super) struct Flow {
    pub inputs: Vec<Variable>,
    pub output: Output,
}

impl Selection<'_, '_> {
    pub(super) fn flow(&self, resolver: &mut Resolver<'_>) -> Result<Flow> {
        let file = self.method.file;
        let db = self.db;
        let mut inputs = Vec::new();
        let mut captured = BTreeSet::new();
        let mut outputs = BTreeSet::new();
        let method = db.symbol(self.method);
        let refs = &db.unit(file).refs;
        let first = refs.partition_point(|r| (r.at.start as usize) < self.range.start);
        for (i, r) in refs.iter().enumerate().skip(first) {
            if i % 128 == 0 {
                self.budget.check()?;
            }
            if r.at.start >= method.extent.end {
                break;
            }
            if r.kind != UseKind::Value || r.receiver != Expr::Unqualified {
                continue;
            }
            let Some(def) = resolver.definition(RefId {
                file,
                local: i as u32,
            }) else {
                continue;
            };
            if def.parameter.is_none() && db.symbol(def.symbol).kind != Kind::Local {
                continue;
            }
            let at = db.definition_span(def).start as usize;
            if self.range.contains(&(r.at.start as usize)) {
                if self.range.contains(&at) {
                    continue;
                }
                if captured.insert(def) {
                    inputs.push(self.variable(def, true)?);
                    if inputs.len() > 120 {
                        return Err(Stop::new(
                            "parameter_limit",
                            "Extract a smaller region with at most 120 inputs.",
                        )
                        .into());
                    }
                }
                if !self.terminal && self.assigned(r.at) {
                    outputs.insert(def);
                }
            } else if self.range.contains(&at) {
                outputs.insert(def);
            }
        }
        if outputs.len() > 1 || (self.terminal && !outputs.is_empty()) {
            let names: Vec<_> = outputs.iter().map(|d| db.definition_name(*d)).collect();
            return Err(Stop::new(
                "multiple_outputs",
                "Select a block with at most one variable to return.",
            )
            .with("variables", serde_json::json!(names))
            .into());
        }
        let output = if self.terminal {
            Output::Return {
                ty: method.ty.clone(),
            }
        } else if let Some(&def) = outputs.first() {
            if captured.contains(&def) {
                Output::Assignment(self.variable(def, true)?)
            } else {
                Output::Declaration(self.variable(def, false)?)
            }
        } else {
            Output::Void { ty: "void" }
        };
        Ok(Flow { inputs, output })
    }

    fn variable(&self, def: Definition, input: bool) -> Result<Variable> {
        let db = self.db;
        let symbol = db.symbol(def.symbol);
        let span = db.definition_span(def);
        let path = db.path(def.symbol.file);
        let name = db.definition_name(def).to_owned();
        let ty = if let Some(index) = def.parameter {
            let ty = &symbol.params[index as usize].ty;
            ty.strip_suffix("...")
                .map_or_else(|| ty.clone(), |element| format!("{element}[]"))
        } else {
            let declaration = self
                .node
                .named_descendant_for_byte_range(span.start as usize, span.end as usize)
                .and_then(|n| n.parent());
            if input
                && declaration.is_some_and(|n| {
                    n.kind() == "variable_declarator" && n.child_by_field_name("value").is_none()
                })
            {
                let message = format!(
                    "Move the declaration of '{name}' into the selection or initialize it first."
                );
                return Err(Stop::new("uninitialized_input", message)
                    .at(path, span)
                    .into());
            }
            if symbol.has_flag("final")
                && matches!(
                    symbol.ty.as_str(),
                    "byte"
                        | "short"
                        | "char"
                        | "int"
                        | "long"
                        | "float"
                        | "double"
                        | "boolean"
                        | "String"
                        | "java.lang.String"
                )
            {
                return Err(Stop::new(
                    "constant_capture",
                    format!("Moving '{name}' could change constant expression evaluation."),
                )
                .at(path, span)
                .into());
            }
            symbol.ty.clone()
        };
        if ty.is_empty() || ty == "var" || ty.contains('|') || ty.contains("//") {
            return Err(Stop::new(
                "unsupported_type",
                format!("Declare '{name}' with a type usable in a Java method signature."),
            )
            .at(path, span)
            .into());
        }
        Ok(Variable { def, name, ty })
    }

    fn assigned(&self, span: Span) -> bool {
        let Some(mut place) = self
            .node
            .named_descendant_for_byte_range(span.start as usize, span.end as usize)
        else {
            return false;
        };
        while let Some(parent) = place.parent() {
            match parent.kind() {
                "parenthesized_expression" => place = parent,
                "update_expression" => return true,
                "assignment_expression" => {
                    return parent.child_by_field_name("left") == Some(place);
                }
                _ => return false,
            }
        }
        false
    }
}
