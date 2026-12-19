//! Optional Java null analysis. Facts travel with the existing control-flow
//! paths and lexical slots. Warnings never participate in definite assignment
//! or validation of generated source.
mod access;
mod arrays;
mod contracts;
mod facts;
mod guards;
mod reads;
mod unboxing;

use super::{Flow, Node, Path, children, expressions::operator};
use crate::{Collector, Severity};
use anyhow::Result;
pub(super) use facts::Facts;
use facts::Value;
use rivo_java::{Resolver, Snapshot};
use std::collections::HashMap;

const DATA: &str = "DataFlowIssue";
const CONSTANT: &str = "ConstantValue";

pub(super) struct Checks<'s> {
    db: &'s Snapshot,
    classpath: &'s rivo_classpath::CheckClasspath,
    file: u32,
    method: Option<rivo_java::SymbolId>,
    primitive_return: bool,
    enhanced: bool,
    array_results: HashMap<usize, u8>,
    simple_objects: bool,
    // AST identities are local to this traversal. Nested calls may start
    // at the same byte but have different contracts and return values.
    choices: HashMap<usize, Value>,
    reads: HashMap<usize, facts::Read>,
    effects: HashMap<usize, contracts::Effect>,
    loop_steps: usize,
    warnings: Vec<(usize, &'static str, Severity, String)>,
}

impl<'s> Checks<'s> {
    pub(super) fn for_method(
        report: &Collector<'_>,
        db: &'s Snapshot,
        classpath: &'s rivo_classpath::CheckClasspath,
        file: u32,
        method: Option<rivo_java::SymbolId>,
        declaration: Node<'_>,
        text: &str,
    ) -> Option<Self> {
        if ![
            DATA,
            CONSTANT,
            "AccessStaticViaInstance",
            "SimplifiableAssertion",
            "LoopStatementsThatDontLoop",
            super::loops::UNCHANGED,
            super::loops::INFINITE,
        ]
        .into_iter()
        .any(|rule| {
            report
                .profile
                .level(rule, Severity::Warning)
                .is_some_and(|s| s >= report.minimum)
        }) {
            return None;
        }
        let unit = db.unit(file);
        let simple_objects = text[declaration.byte_range()].contains("Objects")
            && unit
                .imports
                .iter()
                .any(|i| matches!(i.path.as_str(), "java.util.Objects" | "java.util.*"))
            && !unit
                .imports
                .iter()
                .any(|i| i.path.ends_with(".Objects") && i.path != "java.util.Objects")
            && db
                .types_named(format!("{}.Objects", unit.package).trim_start_matches('.'))
                .is_empty();
        Some(Self {
            db,
            classpath,
            file,
            method,
            enhanced: report.enhanced,
            array_results: HashMap::new(),
            primitive_return: declaration
                .child_by_field_name("type")
                .is_some_and(primitive),
            simple_objects,
            choices: HashMap::new(),
            reads: HashMap::new(),
            effects: HashMap::new(),
            loop_steps: 0,
            warnings: vec![],
        })
    }

    pub(super) fn publish(
        self,
        report: &mut Collector<'_>,
        declaration: Node<'_>,
        text: &str,
    ) -> Result<()> {
        for (byte, id, severity, message) in self.warnings {
            if crate::suppression::java(declaration, text, byte, id) {
                continue;
            }
            let at = report.lines.position(byte)?;
            report.add(at, severity, Some(id), message);
        }
        Ok(())
    }
}

fn primitive(ty: Node<'_>) -> bool {
    matches!(
        ty.kind(),
        "integral_type" | "boolean_type" | "floating_point_type"
    )
}

fn bare(mut n: Node<'_>) -> Node<'_> {
    for _ in 0..32 {
        let Some(inner) = (match n.kind() {
            "parenthesized_expression" => children(n).next(),
            "cast_expression" => n.child_by_field_name("value"),
            _ => None,
        }) else {
            break;
        };
        n = inner;
    }
    n
}

impl Flow<'_> {
    fn slot(&self, n: Node<'_>) -> Option<usize> {
        let n = bare(n);
        if n.kind() == "identifier" {
            self.lookup(self.raw(n), n.start_byte())
        } else {
            None
        }
    }

    pub(super) fn warn(&mut self, n: Node<'_>, id: &'static str, message: String) {
        if !self.path.facts.impossible
            && !self.incomplete
            && let Some(checks) = self.checks.as_mut()
            && checks.warnings.len() < 1000
        {
            checks
                .warnings
                .push((n.start_byte(), id, Severity::Warning, message));
        }
    }

    fn known_null(&mut self, n: Node<'_>) {
        if n.byte_range().len() <= 1024
            && !self.path.facts.impossible
            && let Some(c) = self.checks.as_mut()
            && c.warnings.len() < 1000
        {
            c.warnings.push((
                n.start_byte(),
                CONSTANT,
                Severity::WeakWarning,
                format!("Value '{}' is always 'null'", &self.text[n.byte_range()]),
            ));
        }
    }

    fn value(&self, node: Node<'_>) -> Value {
        let n = bare(node);
        match n.kind() {
            "identifier" => self
                .slot(n)
                .map(|i| self.path.facts.get(i))
                .unwrap_or_default(),
            "null_literal" => Value::Null,
            "array_access" => self.array_value(n),
            "field_access"
                if n.child_by_field_name("field")
                    .is_some_and(|f| self.raw(f) == "length")
                    && n.child_by_field_name("object")
                        .and_then(|o| self.slot(o))
                        .is_some_and(|i| self.locals[i].ty.ends_with("[]")) =>
            {
                Value::NonNull
            }
            "object_creation_expression"
            | "array_creation_expression"
            | "array_initializer"
            | "this"
            | "super"
            | "class_literal"
            | "string_literal"
            | "character_literal"
            | "decimal_integer_literal"
            | "hex_integer_literal"
            | "binary_integer_literal"
            | "octal_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "true"
            | "false"
            | "lambda_expression"
            | "method_reference" => Value::NonNull,
            "method_invocation" if self.objects_arg(n, "requireNonNull").is_some() => {
                Value::NonNull
            }
            "ternary_expression" | "method_invocation" => self
                .checks
                .as_ref()
                .and_then(|c| c.choices.get(&n.id()).copied())
                .unwrap_or_default(),
            _ => Value::Unknown,
        }
    }

    pub(in crate::flow) fn record_value(&mut self, i: usize, rhs: Option<Node<'_>>) {
        let value = rhs.map(|r| self.value(r)).unwrap_or_default();
        if value == Value::Null
            && let Some(node) = rhs.filter(|v| v.kind() == "identifier")
        {
            self.known_null(node);
        }
        if let Some(source) = rhs.and_then(|r| self.slot(r))
            && !rivo_syntax::java_primitive(self.locals[source].ty)
            && !rivo_syntax::java_primitive(self.locals[i].ty)
        {
            self.path.facts.copy(i, source);
        } else {
            self.path.facts.set(i, value);
            if let Some(rhs) = rhs {
                let elements = self.array_shape(rhs);
                if elements != 0 {
                    self.path.facts.set_elements(i, elements);
                }
            }
        }
    }

    pub(in crate::flow) fn choice(&self, n: Node<'_>, field: &str) -> Option<Value> {
        if self.path.facts.impossible {
            return None;
        }
        n.child_by_field_name(field).map(|v| self.value(v))
    }

    pub(in crate::flow) fn record_choice(&mut self, n: Node<'_>, first: Option<Value>) {
        let second = self.choice(n, "alternative");
        let value = match (first, second) {
            (Some(a), Some(b)) => a.join(b),
            (Some(v), _) | (_, Some(v)) => v,
            _ => return,
        };
        if let Some(c) = self.checks.as_mut() {
            c.choices.insert(n.id(), value);
        }
    }
}
