//! Intraprocedural Java flow checks over the existing syntax tree. Each
//! executable starts with its own control targets. No JVM or source rewrite.
mod attempts;
mod expressions;
pub(super) mod fields;
mod jumps;
mod locals;
mod loops;
mod nulls;
mod path;
mod statements;
mod usage;
use crate::{Collector, Severity};
use anyhow::Result;
use path::{Assigned, Path};
use rivo_core::Budget;
pub(super) use statements::condition;
use tree_sitter::Node;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Returns {
    Constructor,
    Void,
    Value,
    Lambda,
}

struct Flow<'s> {
    text: &'s str,
    unit: Option<&'s rivo_syntax::Unit>,
    fields: Option<Box<fields::Effects>>,
    escaped_names: bool,
    budget: &'s Budget,
    returns: Returns,
    path: Path,
    checks: Option<nulls::Checks<'s>>,
    usage: Option<usage::Usage<'s>>,
    locals: Vec<locals::Local<'s>>,
    captures: Vec<locals::Capture>,
    loops: Vec<locals::Loop>,
    targets: Vec<jumps::Target<'s>>,
    issues: Vec<(usize, String)>,
    steps: usize,
    incomplete: bool,
    abrupt_finally: Vec<usize>,
}

fn code(n: Node<'_>) -> bool {
    !matches!(n.kind(), "line_comment" | "block_comment")
}

pub(super) fn children(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let mut cursor = n.walk();
    let mut first = true;
    std::iter::from_fn(move || {
        loop {
            if std::mem::take(&mut first) {
                if !cursor.goto_first_child() {
                    return None;
                }
            } else if !cursor.goto_next_sibling() {
                return None;
            }
            let node = cursor.node();
            if code(node) && (node.is_named() || node.kind() == ";") {
                return Some(node);
            }
        }
    })
}

pub(super) fn check(
    report: &mut Collector<'_>,
    declaration: Node<'_>,
    text: &str,
    db: &rivo_java::Snapshot,
    classpath: &rivo_classpath::CheckClasspath,
    file: u32,
    method: Option<rivo_java::SymbolId>,
) -> Result<Vec<usize>> {
    let checks = nulls::Checks::for_method(report, db, classpath, file, method, declaration, text);
    let usage = usage::Usage::for_method(report, db, file, method);
    let Some(flow) = analyze(
        declaration,
        text,
        report.budget,
        checks,
        usage,
        Some(db.unit(file)),
    )?
    else {
        return Ok(vec![]);
    };
    for (start, description) in flow.issues {
        let at = report.lines.position(start)?;
        report.add(at, Severity::Error, None, description);
    }
    if !flow.incomplete
        && let Some(checks) = flow.checks
    {
        checks.publish(report, declaration, text)?;
    }
    if !flow.incomplete
        && let Some(usage) = flow.usage
    {
        usage.publish(report, declaration, text)?;
    }
    Ok(flow.abrupt_finally)
}

/// Reuse editor control-flow rules to verify generated Java methods. An
/// incomplete traversal is insufficient evidence for a source rewrite.
pub fn verify_java_method(
    declaration: Node<'_>,
    text: &str,
    budget: &Budget,
) -> Result<Option<String>> {
    let Some(flow) = analyze(declaration, text, budget, None, None, None)? else {
        return Ok(Some("Method has no body.".into()));
    };
    if flow.incomplete {
        return Ok(Some(
            "Method exceeds the control-flow analysis limit.".into(),
        ));
    }
    Ok(flow.issues.into_iter().next().map(|(_, message)| message))
}

fn analyze<'a>(
    declaration: Node<'_>,
    text: &'a str,
    budget: &'a Budget,
    checks: Option<nulls::Checks<'a>>,
    usage: Option<usage::Usage<'a>>,
    unit: Option<&'a rivo_syntax::Unit>,
) -> Result<Option<Flow<'a>>> {
    let Some(body) = declaration.child_by_field_name("body") else {
        return Ok(None);
    };
    let returns = match declaration.child_by_field_name("type") {
        None => Returns::Constructor,
        Some(ty) if ty.kind() == "void_type" => Returns::Void,
        Some(_) => Returns::Value,
    };
    let mut flow = Flow::new(declaration, text, budget, returns);
    flow.unit = unit;
    flow.checks = checks;
    flow.usage = usage;
    if let Some(parameters) = declaration.child_by_field_name("parameters") {
        flow.parameters(parameters);
    }
    flow.entry_contracts();
    flow.statement(body, 0)?;
    flow.leave(0);
    if !flow.incomplete && flow.path.open && returns == Returns::Value {
        let close = body.end_byte().saturating_sub(1);
        flow.issue(close, "Missing return statement");
    }
    Ok(Some(flow))
}

impl<'s> Flow<'s> {
    fn new(declaration: Node<'_>, text: &'s str, budget: &'s Budget, returns: Returns) -> Self {
        Self {
            text,
            unit: None,
            fields: None,
            escaped_names: text[declaration.byte_range()].contains("\\u"),
            returns,
            budget,
            path: Path {
                open: true,
                ..Default::default()
            },
            checks: None,
            usage: None,
            locals: Vec::new(),
            captures: Vec::new(),
            loops: Vec::new(),
            targets: Vec::new(),
            issues: Vec::new(),
            steps: 0,
            incomplete: false,
            abrupt_finally: Vec::new(),
        }
    }

    fn raw(&self, n: Node<'_>) -> &'s str {
        &self.text[n.byte_range()]
    }

    fn visit(&mut self, depth: usize) -> Result<bool> {
        if self.steps.is_multiple_of(256) {
            self.budget.check()?;
        }
        self.steps += 1;
        // Keep deep trees and pathological methods off the Rust call stack.
        // Do not infer a missing return from incomplete traversal.
        if depth > 80 || self.steps > 100_000 {
            self.incomplete = true;
        }
        Ok(!self.incomplete)
    }

    fn issue(&mut self, at: usize, description: impl Into<String>) {
        if !self.incomplete && self.issues.len() < 1000 {
            self.issues.push((at, description.into()));
        }
    }
}
