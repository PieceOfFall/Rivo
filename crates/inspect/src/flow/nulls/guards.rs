//! Refine the true and false outcomes independently. Short-circuiting,
//! normal joins and abrupt completion are handled by the shared traversal.
use super::{CONSTANT, Flow, Node, Path, Value, bare, children, operator};
use rivo_java::Resolver;

impl Flow<'_> {
    pub(super) fn objects_arg<'t>(&self, n: Node<'t>, method: &str) -> Option<Node<'t>> {
        if n.kind() != "method_invocation" || self.raw(n.child_by_field_name("name")?) != method {
            return None;
        }
        let qualifier = n.child_by_field_name("object")?;
        match self.raw(qualifier) {
            "java.util.Objects" if self.lookup("java", qualifier.start_byte()).is_none() => {}
            "Objects"
                if self.checks.as_ref()?.simple_objects && self.lookup(
                    "Objects",
                    qualifier.start_byte()
                ).is_none() => {}
            _ => return None,
        }
        children(n.child_by_field_name("arguments")?).next()
    }

    pub(in crate::flow) fn after_call(&mut self, n: Node<'_>) {
        if self.path.facts.has_cells()
            && matches!(n.kind(), "method_invocation" | "object_creation_expression")
            && !self.preserves_cells(n)
        {
            self.path.facts.clear_writes();
        }
        self.contract(n);
        self.call_effect(n, false);
        self.assertion(n);
        if let Some(arg) = self
            .objects_arg(n, "isNull")
            .or_else(|| self.objects_arg(n, "nonNull"))
            && let Some(i) = self.slot(arg)
            && self.path.facts.get(i) == Value::Null
        {
            self.known_null(arg);
        }
        if let Some(arg) = self.objects_arg(n, "requireNonNull")
            && let Some(i) = self.slot(arg)
        {
            if self.path.facts.get(i) == Value::Null
                && let Some(name) = n.child_by_field_name("name")
            {
                self.warn(
                    name,
                    super::DATA,
                    "The call to 'requireNonNull' always fails, according to its method contracts"
                        .to_owned(),
                );
                self.known_null(arg);
            }
            self.path.facts.assume(i, Value::NonNull);
        } else if let Some(key) = self
            .objects_arg(n, "requireNonNull")
            .and_then(|arg| self.read_key(arg))
        {
            self.path.facts.assume_read(key, Value::NonNull);
        }
    }

    pub(super) fn guard(&self, n: Node<'_>) -> Option<(usize, bool)> {
        let n = bare(n);
        match n.kind() {
            "binary_expression" if matches!(operator(n), Some("==" | "!=")) => {
                let l = bare(n.child_by_field_name("left")?);
                let r = bare(n.child_by_field_name("right")?);
                let target = match (l.kind(), r.kind()) {
                    ("null_literal", _) => r,
                    (_, "null_literal") => l,
                    _ if self.value(l) == Value::Null && self.slot(r).is_some() => r,
                    _ if self.value(r) == Value::Null && self.slot(l).is_some() => l,
                    _ => return None,
                };
                Some((self.slot(target)?, operator(n) == Some("==")))
            }
            "method_invocation" => {
                if let Some(arg) = self.objects_arg(n, "isNull") {
                    return Some((self.slot(arg)?, true));
                }
                let arg = self.objects_arg(n, "nonNull")?;
                Some((self.slot(arg)?, false))
            }
            _ => None,
        }
    }

    pub(in crate::flow) fn refine_loop_exit(&self, n: Node<'_>, exit: &mut Path) {
        if let Some((i, null)) = self.guard(n) {
            exit.facts
                .set(i, if null { Value::NonNull } else { Value::Null });
        }
    }

    fn known_comparison(&self, test: Node<'_>, l: Node<'_>, r: Node<'_>) -> Option<bool> {
        if l.kind() == "identifier"
            && r.kind() == "identifier"
            && let (Some(i), Some(j)) = (self.slot(l), self.slot(r))
            && self.path.facts.aliases(i, j)
        {
            return Some(operator(test) == Some("=="));
        }
        let same = match (self.value(l), self.value(r)) {
            (Value::Null, Value::Null) => true,
            (Value::Null, Value::NonNull) | (Value::NonNull, Value::Null)
                if l.kind() == "method_invocation" || r.kind() == "method_invocation" =>
            {
                false
            }
            _ => return None,
        };
        Some((operator(test) == Some("==")) == same)
    }

    pub(in crate::flow) fn refine(&mut self, test: Node<'_>) -> (Path, Path) {
        let mut yes = self.path.clone();
        let mut no = self.path.clone();
        if let Some((i, null)) = self.guard(test) {
            let (is_null, not_null) = if null {
                (&mut yes, &mut no)
            } else {
                (&mut no, &mut yes)
            };
            is_null.facts.assume(i, Value::Null);
            not_null.facts.assume(i, Value::NonNull);
            self.logical_result(test, &yes, &no);
        } else if let Some((key, null)) = self.guarded_read(test) {
            let (absent, present) = if null {
                (&mut yes, &mut no)
            } else {
                (&mut no, &mut yes)
            };
            absent.facts.assume_read(key, Value::Null);
            present.facts.assume_read(key, Value::NonNull);
            self.logical_result(test, &yes, &no);
        } else if let Some((i, key, null)) = self.array_guard(test) {
            let (is_null, present) = if null {
                (&mut yes, &mut no)
            } else {
                (&mut no, &mut yes)
            };
            is_null.facts.assume_index(i, key, Value::Null);
            present.facts.assume_index(i, key, Value::NonNull);
            self.logical_result(test, &yes, &no);
        } else if test.kind() == "method_invocation"
            && let Some(effect) = self.checks.as_ref().and_then(|c| c.effects.get(&test.id()))
        {
            effect.refine(&mut yes, &mut no);
            self.logical_result(test, &yes, &no);
        } else if test.kind() == "instanceof_expression"
            && let Some(i) = test.child_by_field_name("left").and_then(|n| self.slot(n))
        {
            self.check_instanceof(test, i);
            yes.facts.assume(i, Value::NonNull);
        } else if test.kind() == "binary_expression"
            && matches!(operator(test), Some("==" | "!="))
            && let (Some(l), Some(r)) = (
                test.child_by_field_name("left"),
                test.child_by_field_name("right"),
            )
            && let Some(equal) = self.known_comparison(test, l, r)
        {
            yes.facts.impossible |= !equal;
            no.facts.impossible |= equal;
            self.logical_result(test, &yes, &no);
        } else if test.kind() == "true" {
            no.facts.impossible = true;
        } else if test.kind() == "false" {
            yes.facts.impossible = true;
        }
        (yes, no)
    }

    pub(in crate::flow) fn logical_result(&mut self, n: Node<'_>, yes: &Path, no: &Path) {
        if yes.facts.impossible == no.facts.impossible || n.byte_range().len() > 1024 {
            return;
        }
        let result = no.facts.impossible;
        let context = if n.parent().is_some_and(|p| {
            matches!(operator(p), Some("&&" | "||")) && p.child_by_field_name("right") == Some(n)
        }) {
            " when reached"
        } else {
            ""
        };
        if !self.incomplete
            && let Some(c) = self.checks.as_mut()
            && c.warnings.len() < 1000
        {
            c.warnings.push((
                n.start_byte(),
                CONSTANT,
                crate::Severity::Warning,
                format!(
                    "Condition '{}' is always '{result}'{context}",
                    &self.text[n.byte_range()]
                ),
            ));
        }
    }
}

impl Flow<'_> {
    /// A condition can observe writes from earlier iterations. Widen only
    /// modified slots. An independent null check still narrows either branch.
    pub(in crate::flow) fn loop_inputs(
        &mut self,
        node: Node<'_>,
        inputs: &mut super::super::loops::Inputs<'_>,
    ) -> anyhow::Result<()> {
        let widen =
            !self.path.facts.is_empty() && (!self.locals.is_empty() || self.path.facts.has_reads());
        if !widen && !inputs.needs_body() {
            return Ok(());
        }
        let mut walker = node.walk();
        while let Some(c) = self.checks.as_mut() {
            c.loop_steps += 1;
            if c.loop_steps.is_multiple_of(256) {
                self.budget.check()?;
            }
            if c.loop_steps > 100_000 {
                // Keep this optional pre-pass separate from the language
                // analysis budget. An incomplete method yields no warnings.
                self.checks = None;
                break;
            }
            let child = walker.node();
            let target = match child.kind() {
                "assignment_expression" => child.child_by_field_name("left"),
                "update_expression" => children(child).next(),
                _ => None,
            };
            inputs.observe(self.text, child, target);
            self.call_effect(child, true);
            if target.is_some_and(|n| self.slot(n).is_none()) {
                self.path.facts.invalidate_reads();
            }
            if self.path.facts.has_cells()
                && (matches!(
                    child.kind(),
                    "method_invocation" | "object_creation_expression"
                ) || target.is_some_and(|p| bare(p).kind() == "array_access"))
            {
                self.path.facts.clear_writes();
            }
            if widen && let Some(i) = target.and_then(|n| self.slot(n)) {
                let widened = self.path.facts.get(i).join(Value::Unknown);
                self.path.facts.set(i, widened);
            }
            if !matches!(
                child.kind(),
                "lambda_expression" | "class_body" | "class_declaration"
            ) && walker.goto_first_child()
            {
                continue;
            }
            while !walker.goto_next_sibling() {
                if !walker.goto_parent() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

impl Flow<'_> {
    fn check_instanceof(&mut self, test: Node<'_>, i: usize) {
        let Some(checks) = self.checks.as_ref() else {
            return;
        };
        let Some(right) = test.child_by_field_name("right") else {
            return;
        };
        if test.child_by_field_name("name").is_some() || test.byte_range().len() > 1024 {
            return;
        }
        let Some(value) = self.original_value(i, test) else {
            return;
        };
        let Some(left) = test.child_by_field_name("left") else {
            return;
        };
        let Some(id) = checks
            .db
            .reference_at(checks.file, bare(left).start_byte() as u32)
        else {
            return;
        };
        let Some(local) = checks.db.reference(id).owner() else {
            return;
        };
        let mut resolver = Resolver::new(checks.db);
        let owner = rivo_java::SymbolId {
            file: checks.file,
            local,
        };
        let Some((full, short)) = resolver.standalone_type(owner, self.text, value) else {
            return;
        };
        let expected = self.raw(right);
        if (full == expected || short == expected) && self.path.facts.get(i) == Value::Unknown {
            self.warn(
                test,
                super::DATA,
                format!(
                    "Condition '{}' is redundant and can be replaced with a null check",
                    self.raw(test)
                ),
            );
        }
    }
}
