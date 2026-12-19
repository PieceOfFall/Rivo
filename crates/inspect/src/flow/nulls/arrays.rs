//! Track element annotations and individual guarded reads on stable arrays.
use super::{Flow, Node, Resolver, Value, bare, children, facts::Subscript, operator};

impl Flow<'_> {
    pub(super) fn array_shape(&self, expr: Node<'_>) -> u8 {
        let mut depth = 0;
        let mut n = bare(expr);
        while n.kind() == "array_access" {
            let Some(array) = n.child_by_field_name("array") else {
                return 0;
            };
            depth += 1;
            if depth >= 8 {
                return 0;
            }
            n = bare(array);
        }
        let mask = if let Some(i) = self.slot(n) {
            self.path.facts.elements(i)
        } else {
            self.checks
                .as_ref()
                .and_then(|c| c.array_results.get(&n.id()))
                .copied()
                .unwrap_or_default()
        };
        mask >> depth
    }

    fn subscript(&self, access: Node<'_>) -> Option<Subscript> {
        let mut n = access.child_by_field_name("index")?;
        for _ in 0..32 {
            if n.kind() != "parenthesized_expression" {
                break;
            }
            n = children(n).next()?;
        }
        match n.kind() {
            "identifier" => self
                .lookup(self.raw(n), n.start_byte())
                .map(Subscript::Local),
            "decimal_integer_literal" => self.raw(n).parse().ok().map(Subscript::Constant),
            _ => None,
        }
    }

    pub(super) fn array_value(&self, access: Node<'_>) -> Value {
        let Some(array) = access.child_by_field_name("array") else {
            return Value::Unknown;
        };
        if self.path.facts.has_cells()
            && let Some(i) = self.slot(array)
            && let Some(key) = self.subscript(access)
            && let Some(value) = self.path.facts.cell(i, key)
        {
            return value;
        }
        if self.array_shape(array) & 1 != 0 {
            Value::Nullable
        } else {
            Value::Unknown
        }
    }

    pub(super) fn array_guard(&self, test: Node<'_>) -> Option<(usize, Subscript, bool)> {
        if !matches!(operator(test), Some("==" | "!=")) {
            return None;
        }
        let a = bare(test.child_by_field_name("left")?);
        let b = bare(test.child_by_field_name("right")?);
        let array = match (a.kind(), b.kind()) {
            ("array_access", "null_literal") => a,
            ("null_literal", "array_access") => b,
            _ => return None,
        };
        let i = self.slot(array.child_by_field_name("array")?)?;
        Some((i, self.subscript(array)?, operator(test) == Some("==")))
    }

    pub(super) fn preserves_cells(&self, call: Node<'_>) -> bool {
        // Appending a literal to a JDK buffer does not call user code.
        if !call
            .child_by_field_name("name")
            .is_some_and(|n| self.raw(n) == "append")
            || !call.child_by_field_name("arguments").is_some_and(|args| {
                children(args).all(|n| {
                    matches!(
                        n.kind(),
                        "string_literal" | "character_literal" | "decimal_integer_literal"
                    )
                })
            })
        {
            return false;
        }
        let Some(checks) = self.checks.as_ref() else {
            return false;
        };
        let Some(name) = call.child_by_field_name("name") else {
            return false;
        };
        let Some(site) = checks
            .db
            .reference_at(checks.file, name.start_byte() as u32)
        else {
            return false;
        };
        Resolver::new(checks.db)
            .api_method(site, None)
            .is_some_and(|method| {
                matches!(
                    method.owner.as_str(),
                    "java.lang.StringBuilder" | "java.lang.StringBuffer"
                )
            })
    }

    pub(in crate::flow) fn array_write(&mut self, access: Node<'_>, node: Node<'_>) {
        let Some(i) = access
            .child_by_field_name("array")
            .and_then(|n| self.slot(n))
        else {
            self.path.facts.clear_writes();
            return;
        };
        let index = self.subscript(access);
        // An unknown index may invalidate any earlier write. An assignment
        // inside the right-hand side can also rebind the array's slot.
        let right = node.child_by_field_name("right");
        if right.is_some_and(may_rebind) {
            self.path.facts.clear_writes();
            return;
        }
        let value = right
            .filter(|_| operator(node) == Some("="))
            .map(|v| self.value(v))
            .unwrap_or_default();
        self.path.facts.write_index(i, index, value);
    }
}

/// The array receiver and subscript are evaluated before the RHS. If
/// either can change while evaluating it, do not record a value under
/// the new bindings. Bound the look-ahead even on nested assignments.
fn may_rebind(expr: Node<'_>) -> bool {
    let mut cursor = expr.walk();
    for _ in 0..256 {
        let kind = cursor.node().kind();
        if matches!(kind, "assignment_expression" | "update_expression") {
            return true;
        }
        if !matches!(kind, "lambda_expression" | "class_body" | "string_literal")
            && cursor.goto_first_child()
        {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
        }
    }
    true
}
