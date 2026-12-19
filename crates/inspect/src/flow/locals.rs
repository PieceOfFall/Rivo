use super::{Assigned, Flow, Node, children};
use anyhow::Result;

pub(super) struct Local<'s> {
    name: &'s str,
    pub(super) ty: &'s str,
    pub(super) at: usize,
    pub(super) binding: Option<usize>,
    pattern: Option<u32>,
    group: usize,
    final_: bool,
    initialized: bool,
    changed: bool,
    uninitialized: bool,
    captures: Vec<(usize, bool)>,
}

#[derive(Clone, Copy)]
pub(super) struct Capture {
    pub keep: usize,
    pub class: bool,
}

pub(super) struct Loop {
    keep: usize,
    start: usize,
    assignments: Vec<(usize, usize)>,
}

fn is_final(node: Node<'_>) -> bool {
    children(node)
        .any(|c| c.kind() == "modifiers" && c.children(&mut c.walk()).any(|m| m.kind() == "final"))
}

impl<'s> Flow<'s> {
    pub(super) fn leave(&mut self, keep: usize) {
        while self.locals.len() > keep {
            let var = self.locals.pop().unwrap();
            if var.changed && !var.final_ {
                for (at, inner) in var.captures {
                    if inner {
                        self.issue(at, format!("Variable '{}' is accessed from within inner class, needs to be final or effectively final",var.name));
                    } else {
                        self.issue(at,"Variable used in lambda expression should be final or effectively final");
                    }
                }
            }
        }
        self.path.discard_locals(keep);
    }

    pub(super) fn lookup(&self, name: &str, at: usize) -> Option<usize> {
        let visible = |local: &Local<'_>| {
            local
                .pattern
                .is_none_or(|id| self.unit.is_some_and(|u| u.local_visible(id, at as u32)))
        };
        if !self.escaped_names {
            return self
                .locals
                .iter()
                .rposition(|local| local.name == name && visible(local));
        }
        let spelling = rivo_syntax::java_identifier(name);
        self.locals.iter().rposition(|local| {
            rivo_syntax::java_identifier(local.name) == spelling && visible(local)
        })
    }

    pub(super) fn original_value<'tree>(&self, i: usize, site: Node<'tree>) -> Option<Node<'tree>> {
        let local = &self.locals[i];
        if !local.initialized || local.changed {
            return None;
        }
        let mut node = site;
        for _ in 0..96 {
            if node.byte_range().contains(&local.at) {
                let id = node.descendant_for_byte_range(local.at, local.at + 1)?;
                let decl = id.parent().filter(|p| p.kind() == "variable_declarator")?;
                return decl.child_by_field_name("value");
            }
            node = node.parent()?;
        }
        None
    }

    pub(super) fn declare(
        &mut self,
        id: Node<'_>,
        group: Node<'_>,
        initialized: bool,
        parameter: bool,
    ) {
        let name = self.raw(id);
        if name == "_" || self.locals.len() >= 1024 {
            return;
        }
        let pattern = if group.kind() == "instanceof_expression" {
            let Some(id) = self
                .unit
                .and_then(|u| u.pattern_variable_at(id.start_byte() as u32))
            else {
                return;
            };
            Some(id)
        } else {
            None
        };
        if let Some(index) = self.lookup(name, id.start_byte())
            && !self.captures.iter().any(|c| c.class && index < c.keep)
        {
            let message = format!("Variable '{name}' is already defined in the scope");
            if self.locals[index].group == group.start_byte() {
                self.issue(self.locals[index].at, message.clone());
            }
            self.issue(id.start_byte(), message);
        }
        let modifier = if parameter {
            id.parent().unwrap_or(group)
        } else {
            group
        };
        let final_ = is_final(modifier) || modifier.kind() == "resource";
        self.path.set(
            self.locals.len(),
            if parameter {
                Assigned::Yes
            } else {
                Assigned::No
            },
        );
        let ty = if self.checks.is_some() {
            modifier
                .child_by_field_name("type")
                .map(|t| self.raw(t))
                .unwrap_or("")
        } else {
            ""
        };
        let binding = self.declare_usage(id, group, parameter);
        self.locals.push(Local {
            binding,
            pattern,
            name,
            ty,
            at: id.start_byte(),
            group: group.start_byte(),
            final_,
            initialized,
            changed: false,
            uninitialized: false,
            captures: Vec::new(),
        });
    }

    pub(super) fn parameters(&mut self, list: Node<'_>) {
        if list.kind() == "identifier" {
            self.declare(list, list, true, true);
            return;
        }
        for param in children(list) {
            let name = match param.kind() {
                "identifier" => Some(param),
                "spread_parameter" => children(param)
                    .find(|n| n.kind() == "variable_declarator")
                    .and_then(|d| d.child_by_field_name("name")),
                _ => param.child_by_field_name("name"),
            };
            if let Some(name) = name {
                self.declare(name, list, true, true);
            }
        }
    }

    pub(super) fn declaration(&mut self, group: Node<'_>, depth: usize) -> Result<()> {
        for decl in children(group).filter(|d| d.kind() == "variable_declarator") {
            let Some(name) = decl.child_by_field_name("name") else {
                continue;
            };
            let value = decl.child_by_field_name("value");
            let index = self.locals.len();
            self.declare(name, group, value.is_some(), false);
            if let Some(value) = value {
                self.expression(value, depth + 1)?;
                if index < self.locals.len() {
                    self.path.set(index, Assigned::Yes);
                    self.initialized(index, group, value);
                    if self.checks.is_some() {
                        self.record_value(index, Some(value));
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn use_name(&mut self, node: Node<'_>, read: bool, write: bool) {
        let name = self.raw(node);
        let Some(index) = self.lookup(name, node.start_byte()) else {
            return;
        };
        self.access(index, node, write);
        let at = node.start_byte();
        let state = self.path.state(index);
        let local = &mut self.locals[index];
        if let Some(capture) = self.captures.iter().rev().find(|c| index < c.keep)
            && local.captures.last().is_none_or(|v| v.0 != at)
        {
            local.captures.push((at, capture.class));
        }
        if read && matches!(state, Assigned::No | Assigned::Maybe) && !local.uninitialized {
            local.uninitialized = true;
            self.issue(
                at,
                format!("Variable '{name}' might not have been initialized"),
            );
        }
        if !write {
            return;
        }
        let local = &mut self.locals[index];
        if local.final_ && local.initialized {
            self.issue(
                at,
                format!("Cannot assign a value to final variable '{name}'"),
            );
        } else if matches!(state, Assigned::Yes | Assigned::Maybe) {
            local.changed = true;
            if local.final_ {
                self.issue(
                    at,
                    format!("Variable '{name}' might already have been assigned to"),
                );
            }
        } else if state == Assigned::No {
            for frame in &mut self.loops {
                if index < frame.keep {
                    frame.assignments.push((index, at));
                }
            }
        }
        self.path.set(index, Assigned::Yes);
    }

    pub(super) fn begin_loop(&mut self) {
        self.loops.push(Loop {
            keep: self.locals.len(),
            assignments: Vec::new(),
            start: self.steps,
        });
    }

    pub(super) fn end_loop(&mut self, repeats: bool) {
        let frame = self.loops.pop().unwrap();
        if !repeats || !self.path.open {
            return;
        }
        self.loop_reads(frame.keep, frame.start);
        for (index, at) in frame.assignments {
            if !matches!(self.path.state(index), Assigned::Yes | Assigned::Maybe) {
                continue;
            }
            let local = &mut self.locals[index];
            local.changed = true;
            if local.final_ {
                let name = local.name;
                self.issue(at, format!("Variable '{name}' might be assigned in a loop"));
            }
        }
    }
}
