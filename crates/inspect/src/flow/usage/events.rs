//! Attach inspection state to the same declaration, expression and control
//! flow events that drive Java definite assignment.
use super::super::{Flow, Node, expressions::operator};
use super::{Kind, LIMIT, Reaching, Value, Variable, syntax};
use rivo_syntax::{Expr, UseKind};

impl Flow<'_> {
    pub(in crate::flow) fn declare_usage(
        &mut self,
        id: Node<'_>,
        group: Node<'_>,
        parameter: bool,
    ) -> Option<usize> {
        let name = self.raw(id);
        let usage = self.usage.as_mut()?;
        if usage.exhausted || usage.vars.len() >= LIMIT {
            usage.exhausted = true;
            return None;
        }
        let var = usage.vars.len();
        let kind = match group.kind() {
            "local_variable_declaration" => Kind::Local,
            "formal_parameters"
                if group.parent().is_some_and(|p| {
                    matches!(p.kind(), "method_declaration" | "constructor_declaration")
                }) =>
            {
                Kind::Parameter
            }
            _ => Kind::Other,
        };
        let annotated = group.kind() == "local_variable_declaration" && has_annotation(group);
        usage.vars.push(Variable {
            name,
            at: id.start_byte(),
            kind,
            annotated,
            first_read: None,
            reads: 0,
            writes: 0,
            last_read_step: 0,
            alias: None,
            immediate: None,
        });
        if parameter && kind == Kind::Parameter {
            usage.define(
                &mut self.path.reaching,
                self.locals.len(),
                var,
                Value::Entry,
            );
        }
        Some(var)
    }

    pub(in crate::flow) fn initialized(&mut self, slot: usize, group: Node<'_>, value: Node<'_>) {
        let Some(var) = self.locals[slot].binding else {
            return;
        };
        let mut expr = syntax::ungroup(value);
        if expr.kind() == "cast_expression"
            && let Some(inner) = expr.child_by_field_name("value")
        {
            expr = syntax::ungroup(inner);
        }
        let source = if expr.kind() == "identifier" {
            self.lookup(self.raw(expr))
                .and_then(|i| self.locals[i].binding)
        } else {
            None
        };
        let Some(usage) = self.usage.as_mut() else {
            return;
        };
        usage.vars[var].alias = source.filter(|&v| v != var);
        usage.vars[var].immediate = syntax::immediate_use(group);
        usage.define(
            &mut self.path.reaching,
            slot,
            var,
            Value::Initial(value.byte_range()),
        );
    }

    pub(in crate::flow) fn access(&mut self, slot: usize, id: Node<'_>, write: bool) {
        let Some(var) = self.locals[slot].binding else {
            return;
        };
        let Some(usage) = self.usage.as_mut() else {
            return;
        };
        if !write {
            usage.read(
                &self.path.reaching,
                var,
                slot,
                id.start_byte(),
                self.steps,
                syntax::exposed(id),
            );
            return;
        }
        usage.vars[var].writes += 1;
        let Some(expr) = syntax::parent(id) else {
            return;
        };
        let value = match expr.kind() {
            "assignment_expression" => {
                let Some(rhs) = expr.child_by_field_name("right") else {
                    return;
                };
                let raw = syntax::ungroup(rhs);
                let same = operator(expr) == Some("=")
                    && raw.kind() == "identifier"
                    && &self.text[raw.byte_range()] == usage.vars[var].name;
                Value::Assignment {
                    at: id.start_byte(),
                    rhs: rhs.byte_range(),
                    same,
                }
            }
            "update_expression" if expr.start_byte() == id.start_byte() => {
                Value::Postfix(expr.byte_range())
            }
            "update_expression" => Value::Prefix,
            _ => return,
        };
        usage.define(&mut self.path.reaching, slot, var, value);
    }

    pub(in crate::flow) fn loop_reads(&mut self, keep: usize, start: usize) {
        let Some(usage) = self.usage.as_mut() else {
            return;
        };
        for (slot, local) in self.locals.iter().take(keep).enumerate() {
            if let Some(var) = local.binding
                && usage.vars[var].last_read_step >= start
            {
                usage.consume(&self.path.reaching, slot);
            }
        }
    }

    pub(in crate::flow) fn definition_count(&self) -> usize {
        self.usage.as_ref().map_or(0, |u| u.defs.len())
    }

    /// An exception can escape between two assignments. A catch/finally
    /// read may see any value stored in a surviving slot since try entry.
    pub(in crate::flow) fn exceptional_values(
        &self,
        reaching: &mut Reaching,
        first: usize,
        keep: usize,
    ) {
        let Some(usage) = self.usage.as_ref() else {
            return;
        };
        let mut possible = Reaching::default();
        for (id, def) in usage.defs.iter().enumerate().skip(first) {
            if def.slot < keep {
                possible.include(def.slot, id);
            }
        }
        reaching.merge(&possible);
    }

    /// Case labels can refer to local constants and member methods can
    /// capture outer locals. Neither executes as an ordinary expression
    /// on the current path, so preserve reads without applying writes.
    pub(in crate::flow) fn indirect_reads(&mut self, scope: Node<'_>) {
        let Some(usage) = self.usage.as_ref() else {
            return;
        };
        let refs = &usage.unit.refs;
        let first = refs.partition_point(|r| r.at.start < scope.start_byte() as u32);
        let last = refs.partition_point(|r| r.at.start < scope.end_byte() as u32);
        if last - first > LIMIT {
            self.usage = None;
            return;
        }
        for r in &refs[first..last] {
            if r.kind == UseKind::Value
                && r.receiver == Expr::Unqualified
                && let Some(slot) = self.lookup(&r.name)
                && let Some(var) = self.locals[slot].binding
                && let Some(usage) = self.usage.as_mut()
            {
                usage.read(
                    &self.path.reaching,
                    var,
                    slot,
                    r.at.start as usize,
                    self.steps,
                    true,
                );
            }
        }
    }
}

fn has_annotation(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.kind() == "modifiers" {
            let mut mcursor = child.walk();
            if child
                .children(&mut mcursor)
                .any(|m| matches!(m.kind(), "annotation" | "marker_annotation"))
            {
                return true;
            }
        }
    }
    false
}
