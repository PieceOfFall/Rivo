//! Evaluate local reads and writes in Java evaluation order. No user code
//! executes. Calls, array elements and fields cannot assign a local slot.
use super::{Flow, Node, Path, Returns, children, locals::Capture};
use anyhow::Result;

pub(super) fn operator(expr: Node<'_>) -> Option<&'static str> {
    expr.child_by_field_name("operator").map(|op| op.kind())
}

impl Flow<'_> {
    pub(super) fn expression(&mut self, node: Node<'_>, depth: usize) -> Result<()> {
        if !self.visit(depth)? {
            return Ok(());
        }
        match node.kind() {
            "instanceof_expression" => {
                self.operand(node, "left", depth)?;
                if let Some(name) = node.child_by_field_name("name") {
                    self.declare(name, node, true, true);
                }
            }
            "identifier" => {
                self.use_name(node, true, false);
                if self.checks.is_some() {
                    self.check_unboxing(node);
                }
            }
            "assignment_expression" | "update_expression" => {
                let update = node.kind() == "update_expression";
                let mut place = if update {
                    children(node).next()
                } else {
                    node.child_by_field_name("left")
                };
                while let Some(target) = place.filter(|t| t.kind() == "parenthesized_expression") {
                    place = children(target).next();
                }
                let local = place.filter(|p| p.kind() == "identifier");
                if let Some(id) = local {
                    if update || operator(node) != Some("=") {
                        self.use_name(id, true, false);
                        if self.checks.is_some() && update {
                            self.check_unboxing(id);
                        }
                    }
                } else if let Some(expr) = place {
                    self.expression(expr, depth + 1)?;
                }
                self.operand(node, "right", depth)?;
                if self.path.facts.has_reads()
                    && !local.is_some_and(|id| self.lookup(self.raw(id), id.start_byte()).is_some())
                {
                    self.path.facts.invalidate_reads();
                }
                if let Some(access) = place.filter(|p| p.kind() == "array_access")
                    && self.checks.is_some()
                {
                    self.array_write(access, node);
                }
                if let Some(id) = local {
                    self.use_name(id, false, true);
                    if self.checks.is_some()
                        && let Some(index) = self.lookup(self.raw(id), id.start_byte())
                    {
                        let rhs = node
                            .child_by_field_name("right")
                            .filter(|_| operator(node) == Some("="));
                        self.record_value(index, rhs);
                    }
                }
            }
            "method_invocation" | "field_access" | "object_creation_expression" => {
                self.operand(node, "object", depth)?;
                if self.checks.is_some() {
                    self.member_access(node);
                }
                if self.checks.is_some()
                    && node.kind() == "method_invocation"
                    && let Some(list) = node.child_by_field_name("arguments")
                {
                    let required = self.required_arguments(node);
                    for (idx, arg) in children(list).enumerate() {
                        self.expression(arg, depth + 1)?;
                        if required.contains(&idx) {
                            self.check_required_arg(arg);
                        } else {
                            self.check_binary_inferred_arg(node, arg, idx);
                        }
                    }
                } else {
                    self.operand(node, "arguments", depth)?;
                }
                if self.checks.is_some() {
                    self.after_call(node);
                }
                if let Some(class) = children(node).find(|n| n.kind() == "class_body") {
                    self.inner_class(class, depth + 1)?;
                }
            }
            "array_access" => {
                self.operand(node, "array", depth)?;
                if self.checks.is_some() {
                    self.array_access(node);
                }
                self.operand(node, "index", depth)?;
            }
            "method_reference" => {
                if let Some(receiver) = children(node).next() {
                    self.expression(receiver, depth + 1)?;
                    if self.checks.is_some() {
                        self.dereference(receiver);
                    }
                }
            }
            "lambda_expression" => self.lambda(node, depth)?,
            "binary_expression" if matches!(operator(node), Some("&&" | "||")) => {
                let (mut yes, no) = self.branches(node, depth + 1)?;
                yes.merge(&no);
                self.path = yes;
            }
            "ternary_expression" => {
                if let Some(test) = node.child_by_field_name("condition") {
                    let (yes, no) = self.branches(test, depth + 1)?;
                    self.path = yes;
                    self.operand(node, "consequence", depth)?;
                    let first_value = self
                        .checks
                        .as_ref()
                        .and_then(|_| self.choice(node, "consequence"));
                    let first = std::mem::replace(&mut self.path, no);
                    self.operand(node, "alternative", depth)?;
                    if self.checks.is_some() {
                        self.record_choice(node, first_value);
                    }
                    self.path.merge(&first);
                }
            }
            "cast_expression" => self.operand(node, "value", depth)?,
            "switch_expression" => self.switch(node, depth, true)?,
            "string_literal" | "character_literal" | "modifiers" | "marker_annotation"
            | "annotation" | "type_arguments" | "class_literal" | "class_body"
            | "type_identifier" => {}
            _ => {
                for child in children(node) {
                    self.expression(child, depth + 1)?;
                }
            }
        }
        if let Some(fields) = &mut self.fields {
            fields.apply(node, &mut self.path);
        }
        Ok(())
    }

    pub(super) fn operand(&mut self, node: Node<'_>, field: &str, depth: usize) -> Result<()> {
        if let Some(expr) = node.child_by_field_name(field) {
            self.expression(expr, depth + 1)?;
        }
        Ok(())
    }

    /// A short-circuited RHS may run on only one of the two outcomes.
    pub(super) fn branches(&mut self, test: Node<'_>, depth: usize) -> Result<(Path, Path)> {
        if self.visit(depth)? {
            if test.kind() == "parenthesized_expression"
                && let Some(inner) = children(test).next()
            {
                return self.branches(inner, depth + 1);
            }
            let op = operator(test);
            if op == Some("!")
                && let Some(inner) = test.child_by_field_name("operand")
            {
                let (yes, no) = self.branches(inner, depth + 1)?;
                return Ok((no, yes));
            }
            if test.kind() == "binary_expression"
                && matches!(op, Some("&&" | "||"))
                && let (Some(left), Some(right)) = (
                    test.child_by_field_name("left"),
                    test.child_by_field_name("right"),
                )
            {
                let (mut yes, mut no) = self.branches(left, depth + 1)?;
                if op == Some("&&") {
                    self.path = yes;
                    let skipped = self.path.facts.impossible;
                    let (pass, fail) = self.branches(right, depth + 1)?;
                    no.merge(&fail);
                    if self.checks.is_some()
                        && (skipped || !pass.facts.impossible || !fail.facts.impossible)
                    {
                        self.logical_result(test, &pass, &no);
                    }
                    return Ok((pass, no));
                }
                self.path = no;
                let skipped = self.path.facts.impossible;
                let (pass, fail) = self.branches(right, depth + 1)?;
                yes.merge(&pass);
                if self.checks.is_some()
                    && (skipped || !pass.facts.impossible || !fail.facts.impossible)
                {
                    self.logical_result(test, &yes, &fail);
                }
                return Ok((yes, fail));
            }
            self.expression(test, depth + 1)?;
            if self.checks.is_some() {
                return Ok(self.refine(test));
            }
        }
        Ok((self.path.clone(), self.path.clone()))
    }

    fn lambda(&mut self, node: Node<'_>, depth: usize) -> Result<()> {
        let keep = self.locals.len();
        let outer = self.path.clone();
        let targets = std::mem::take(&mut self.targets);
        let loops = std::mem::take(&mut self.loops);
        let returns = std::mem::replace(&mut self.returns, Returns::Lambda);
        // Capturing an effectively final array freezes the reference, not
        // the contents observed when the lambda eventually executes.
        self.path.facts.clear_writes();
        self.path.facts.invalidate_reads();
        self.captures.push(Capture { keep, class: false });
        if let Some(params) = node.child_by_field_name("parameters") {
            self.parameters(params);
        }
        if let Some(body) = node.child_by_field_name("body") {
            if body.kind() == "block" {
                self.statement(body, depth + 1)?;
            } else {
                self.expression(body, depth + 1)?;
            }
        }
        self.leave(keep);
        self.captures.pop();
        self.returns = returns;
        self.targets = targets;
        self.loops = loops;
        self.path = outer;
        Ok(())
    }

    pub(super) fn inner_class(&mut self, node: Node<'_>, depth: usize) -> Result<()> {
        let keep = self.locals.len();
        let outer = self.path.clone();
        self.indirect_reads(node);
        self.captures.push(Capture { keep, class: true });
        // Collect fields first so shadowed locals are never classified as
        // captures. Member functions have separately checked executables.
        for field in children(node).filter(|n| n.kind() == "field_declaration") {
            for decl in children(field).filter(|n| n.kind() == "variable_declarator") {
                if let Some(name) = decl.child_by_field_name("name") {
                    self.declare(name, field, true, true);
                }
            }
        }
        for field in children(node).filter(|n| n.kind() == "field_declaration") {
            for decl in children(field).filter(|n| n.kind() == "variable_declarator") {
                self.operand(decl, "value", depth + 1)?;
            }
        }
        self.leave(keep);
        self.captures.pop();
        self.path = outer;
        Ok(())
    }
}
