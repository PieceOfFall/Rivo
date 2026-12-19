//! Report only facts that survived the whole method. Source positions and
//! suppression scopes belong to the expression highlighted by the rule.
use super::{Collector, Kind, Node, Severity, Usage, Value};
use anyhow::Result;

const DEAD: &str = "UnusedAssignment";
const LOCAL: &str = "UnnecessaryLocalVariable";
const PARAMETER: &str = "ParameterCanBeLocal";
pub(super) const RULES: [&str; 6] = [
    DEAD,
    LOCAL,
    PARAMETER,
    "unused",
    "DataFlowIssue",
    "SillyAssignment",
];

impl Usage<'_> {
    pub(in crate::flow) fn publish(
        &self,
        report: &mut Collector<'_>,
        method: Node<'_>,
        text: &str,
    ) -> Result<()> {
        if self.exhausted {
            return Ok(());
        }
        let budget = report.budget;
        let mut emit = |at: usize, id: &str, message: String| -> Result<()> {
            if report.problems.len() < 1000 && !crate::suppression::java(method, text, at, id) {
                report.add(
                    report.lines.position(at)?,
                    Severity::Warning,
                    Some(id),
                    message,
                );
            }
            Ok(())
        };
        for (i, v) in self.vars.iter().enumerate() {
            if i.is_multiple_of(256) {
                budget.check()?;
            }
            if v.kind != Kind::Local || v.name.len() > 512 {
                continue;
            }
            let name = v.name;
            if v.reads == 0 {
                if name.starts_with("ignored")
                    || name.starts_with("unused")
                    || name == "serialVersionUID"
                {
                    continue;
                }
                let state = if v.writes == 0 {
                    "never used"
                } else {
                    "assigned but never accessed"
                };
                emit(v.at, "unused", format!("Variable '{name}' is {state}"))?;
            } else if !v.annotated
                && v.writes == 0
                && ((v.reads == 1 && v.immediate.is_some() && v.first_read == v.immediate)
                    || v.alias.is_some_and(|from| self.vars[from].writes == 0))
            {
                emit(v.at, LOCAL, format!("Local variable '{name}' is redundant"))?;
            }
        }
        for (i, def) in self.defs.iter().enumerate() {
            if i.is_multiple_of(256) {
                budget.check()?;
            }
            let v = &self.vars[def.var];
            let name = v.name;
            if name.len() > 512 || v.kind == Kind::Other {
                continue;
            }
            if let Value::Assignment {
                at,
                rhs,
                same: true,
            } = &def.value
            {
                emit(
                    *at,
                    "DataFlowIssue",
                    "Variable is already assigned to this value".into(),
                )?;
                emit(
                    rhs.start,
                    "SillyAssignment",
                    format!("Variable '{name}' is assigned to itself"),
                )?;
                continue;
            }
            if def.used {
                continue;
            }
            match &def.value {
                Value::Entry if v.kind == Kind::Pattern && v.writes > 0 => {
                    emit(
                        v.at,
                        DEAD,
                        format!("The value of pattern variable '{name}' is never used"),
                    )?;
                }
                Value::Entry
                    if v.kind == Kind::Parameter
                        && self.parameter_hints
                        && v.reads > 0
                        && v.writes > 0 =>
                {
                    emit(
                        v.at,
                        PARAMETER,
                        "Parameter can be converted to a local variable".into(),
                    )?;
                }
                Value::Initial(expr) if v.reads > 0 && expr.len() <= 512 => {
                    let rhs = &text[expr.clone()];
                    emit(
                        expr.start,
                        DEAD,
                        format!("Variable '{name}' initializer '{rhs}' is redundant"),
                    )?;
                }
                Value::Assignment { at, rhs, .. } if rhs.len() <= 512 => {
                    let value = &text[rhs.clone()];
                    emit(
                        *at,
                        DEAD,
                        format!("The value '{value}' assigned to '{name}' is never used"),
                    )?;
                }
                Value::Postfix(expr) if expr.len() <= 512 => {
                    let value = &text[expr.clone()];
                    emit(
                        expr.start,
                        DEAD,
                        format!("The value changed at '{value}' is never used"),
                    )?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
