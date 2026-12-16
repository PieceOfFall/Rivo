use super::{Flow, Node, Path, Returns, children, jumps::Kind};
use anyhow::Result;

pub(crate) fn condition(node: Node<'_>) -> Option<Node<'_>> {
    let cond = node.child_by_field_name("condition")?;
    if node.kind() != "for_statement" && cond.kind() == "parenthesized_expression" {
        children(cond).next()
    } else {
        Some(cond)
    }
}

fn constant(mut expr: Node<'_>) -> Option<bool> {
    let mut inverted = false;
    for _ in 0..32 {
        match expr.kind() {
            "true" => return Some(!inverted),
            "false" => return Some(inverted),
            "parenthesized_expression" => expr = children(expr).next()?,
            "unary_expression" if expr.child_by_field_name("operator")?.kind() == "!" => {
                inverted = !inverted;
                expr = expr.child_by_field_name("operand")?;
            }
            _ => return None,
        }
    }
    None
}

impl<'s> Flow<'s> {
    pub(super) fn statement(&mut self, node: Node<'_>, depth: usize) -> Result<()> {
        if !self.visit(depth)? {
            return Ok(());
        }
        match node.kind() {
            "block" | "constructor_body" | "switch_block_statement_group" | "switch_rule" => {
                let keep = self.locals.len();
                for stmt in children(node) {
                    if stmt.kind() == "switch_label" {
                        self.indirect_reads(stmt);
                        continue;
                    }
                    if !self.path.open {
                        self.issue(stmt.start_byte(), "Unreachable statement");
                        break;
                    }
                    self.statement(stmt, depth + 1)?;
                }
                if node.kind() != "switch_block_statement_group" {
                    self.leave(keep);
                }
            }
            "local_variable_declaration" => self.declaration(node, depth)?,
            "expression_statement" | "explicit_constructor_invocation" | "throw_statement" => {
                self.expression(node, depth + 1)?;
                if node.kind() == "throw_statement" {
                    if self.checks.is_some()
                        && let Some(value) = children(node).next()
                    {
                        self.require_reference(value);
                    }
                    self.path.open = false;
                }
            }
            "return_statement" => {
                let value = children(node).find(|n| n.is_named());
                if let Some(expr) = value {
                    self.expression(expr, depth + 1)?;
                    self.return_contract(expr);
                }
                match (self.returns, value.is_some()) {
                    (Returns::Void, true) => self.issue(
                        node.start_byte(),
                        "Cannot return a value from a method with void result type",
                    ),
                    (Returns::Constructor, true) => self.issue(
                        node.start_byte(),
                        "Cannot return a value from a constructor",
                    ),
                    (Returns::Value, false) => {
                        self.issue(node.start_byte(), "Missing return value")
                    }
                    _ => {}
                }
                self.path.open = false;
            }
            "if_statement" => self.conditional(node, depth)?,
            "for_statement" | "enhanced_for_statement" | "while_statement" | "do_statement" => {
                self.loop_body(node, None, depth)?;
            }
            "assert_statement" => self.assertion_statement(node, depth)?,
            "yield_statement" => {
                self.expression(node, depth + 1)?;
                self.yield_value();
            }
            "synchronized_statement" => {
                if let Some(lock) = children(node).find(|n| n.kind() == "parenthesized_expression")
                {
                    self.expression(lock, depth + 1)?;
                    if self.checks.is_some() {
                        self.dereference(lock);
                    }
                }
                self.child(node, "body", depth)?;
            }
            "class_declaration" => {
                if let Some(class) = node.child_by_field_name("body") {
                    self.inner_class(class, depth + 1)?;
                }
            }
            "labeled_statement" => self.labeled(node, depth)?,
            "break_statement" | "continue_statement" => self.jump(node),
            "switch_expression" => self.switch(node, depth, false)?,
            "try_statement" | "try_with_resources_statement" => self.attempt(node, depth)?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn child(&mut self, node: Node<'_>, field: &str, depth: usize) -> Result<()> {
        if let Some(child) = node.child_by_field_name(field) {
            self.statement(child, depth + 1)?;
        }
        Ok(())
    }

    /// The detail expression is evaluated only on the failing edge. The
    /// JVM can disable assertions, so stores in the test are only possible
    /// assignments. Null checks still describe the intended normal case.
    fn assertion_statement(&mut self, node: Node<'_>, depth: usize) -> Result<()> {
        let mut parts = children(node).filter(|n| n.is_named());
        let Some(test) = parts.next() else {
            return Ok(());
        };
        let mut disabled = self.path.clone();
        let (pass, fail) = self.branches(test, depth + 1)?;
        if let Some(message) = parts.next() {
            self.path = fail;
            self.expression(message, depth + 1)?;
        }
        disabled.may_have_written(&pass);
        disabled.facts = pass.facts;
        self.path = disabled;
        Ok(())
    }

    fn conditional(&mut self, node: Node<'_>, depth: usize) -> Result<()> {
        let Some(test) = condition(node) else {
            return Ok(());
        };
        let (yes, no) = self.branches(test, depth + 1)?;
        self.path = yes;
        self.child(node, "consequence", depth)?;
        let then = std::mem::replace(&mut self.path, no);
        self.child(node, "alternative", depth)?;
        // Both statements are reachable even for literal conditions. The
        // assignment after if (true) can still be definite (JLS 14.22, 16).
        if constant(test) == Some(true) && then.open {
            self.path.values.clone_from(&then.values);
        }
        self.path.merge(&then);
        Ok(())
    }

    pub(super) fn loop_body(
        &mut self,
        node: Node<'_>,
        label: Option<&'s str>,
        depth: usize,
    ) -> Result<()> {
        let keep = self.locals.len();
        for init in node.children_by_field_name("init", &mut node.walk()) {
            if init.kind() == "local_variable_declaration" {
                self.declaration(init, depth + 1)?;
            } else {
                self.expression(init, depth + 1)?;
            }
        }
        if node.kind() == "enhanced_for_statement" {
            self.operand(node, "value", depth)?;
            if self.checks.is_some()
                && let Some(value) = node.child_by_field_name("value")
            {
                self.require_reference(value);
            }
            if let Some(name) = node.child_by_field_name("name") {
                self.declare(name, node, true, true);
            }
        }
        let once = node.kind() == "do_statement";
        let test = condition(node);
        let known = if test.is_none() && node.kind() == "for_statement" {
            Some(true)
        } else {
            test.and_then(constant)
        };
        if !once
            && known == Some(false)
            && let Some(test) = test
        {
            self.issue(
                test.start_byte(),
                "Loop condition is always false making the loop body unreachable",
            );
            self.leave(keep);
            return Ok(());
        }
        let mut inputs = super::loops::Inputs::new(self, test, known);
        let loop_facts = if self.checks.is_some() {
            let entry = self.path.facts.clone();
            self.loop_inputs(node, &mut inputs)?;
            Some((entry, self.path.facts.clone()))
        } else {
            None
        };
        self.begin_loop();
        let skip = if !once && let Some(test) = test {
            let (yes, no) = self.branches(test, depth + 1)?;
            self.path = yes;
            no
        } else {
            self.path.clone()
        };
        self.enter(Kind::Loop, label);
        self.child(node, "body", depth)?;
        let target = self.targets.pop().unwrap();
        self.path.merge(&target.continues);
        // Both normal completion and a continue targeting this loop can
        // reach the next iteration. An inner break alone says nothing about it.
        if !self.path.open
            && self.checks.is_some()
            && let Some(keyword) = super::loops::keyword(node)
        {
            self.warn(
                node,
                "LoopStatementsThatDontLoop",
                format!("'{keyword}' statement does not loop"),
            );
        }
        if self.path.open {
            for update in node.children_by_field_name("update", &mut node.walk()) {
                self.expression(update, depth + 1)?;
            }
        }
        let mut exit = skip;
        if !once && let Some((entry, widened)) = loop_facts {
            exit.facts.first_exit(&entry, &widened);
        }
        if once
            && self.path.open
            && let Some(test) = test
        {
            if known == Some(false) {
                self.warn(test, "ConstantValue", "Condition is always false".into());
            }
            let (next, stop) = self.branches(test, depth + 1)?;
            self.path = next;
            exit = stop;
        }
        inputs.finish(self, node, target.breaks.open);
        self.end_loop(known != Some(false));
        if known == Some(true) {
            self.path = Path::default();
        } else if once {
            if self.path.open {
                self.path = exit;
            }
        } else {
            // The last test must have failed. Preserve assignments made on
            // its false branch even when the loop body did not assign.
            if self.path.open {
                exit.may_have_written(&self.path);
                exit.facts.join(&self.path.facts);
                if self.checks.is_some()
                    && let Some(condition) = test
                {
                    self.refine_loop_exit(condition, &mut exit);
                }
            }
            self.path = exit;
        }
        self.path.merge(&target.breaks);
        self.leave(keep);
        Ok(())
    }

    pub(super) fn switch(&mut self, node: Node<'_>, depth: usize, as_value: bool) -> Result<()> {
        let Some(block) = node.child_by_field_name("body") else {
            return Ok(());
        };
        self.operand(node, "condition", depth)?;
        if self.checks.is_some()
            && let Some(value) = condition(node)
            && !children(block)
                .filter(|n| n.kind().starts_with("switch_"))
                .flat_map(children)
                .any(|n| {
                    n.kind() == "switch_label" && children(n).any(|c| c.kind() == "null_literal")
                })
        {
            self.dereference(value);
        }
        let keep = self.locals.len();
        let entry = std::mem::take(&mut self.path);
        let mut fallback = false;
        let mut exits = Path::default();
        self.enter(
            if as_value {
                Kind::SwitchValue
            } else {
                Kind::Switch
            },
            None,
        );
        for group in children(block) {
            // A pattern or null case makes this an enhanced switch, which
            // Java requires to be exhaustive even without a default label.
            fallback |= children(group)
                .filter(|c| c.kind() == "switch_label")
                .any(|label| {
                    self.raw(label).starts_with("default")
                        || children(label).any(|c| matches!(c.kind(), "pattern" | "null_literal"))
                });
            self.path.merge(&entry);
            self.statement(group, depth + 1)?;
            if group.kind() == "switch_rule" {
                exits.merge(&std::mem::take(&mut self.path));
            }
        }
        if !fallback {
            self.path.merge(&entry);
        }
        self.path.merge(&exits);
        self.path.merge(&self.targets.pop().unwrap().breaks);
        self.leave(keep);
        Ok(())
    }
}
