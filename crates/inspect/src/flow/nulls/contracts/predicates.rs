//! Record only facts implied by an observed outcome. For example a
//! successful call with "false, _ -> fail" implies that argument one held.
use super::{Flow, Node, Requirement, Test, Value, bare, operator};

impl Flow<'_> {
    pub(super) fn satisfied(&self, arg: Node<'_>, test: Test, input: Value) -> Option<bool> {
        match test {
            Test::IsNull(null) => match input {
                Value::NonNull => Some(!null),
                Value::Null => Some(null),
                _ => None,
            },
            Test::Boolean(expected) => {
                let arg = bare(arg);
                match arg.kind() {
                    "true" => Some(expected),
                    "false" => Some(!expected),
                    _ => {
                        let (i, null) = self.guard(arg)?;
                        match self.path.facts.get(i) {
                            Value::Null => Some(expected == null),
                            Value::NonNull => Some(expected != null),
                            _ => None,
                        }
                    }
                }
            }
        }
    }

    pub(super) fn exclude(&self, arg: Node<'_>, test: Test, out: &mut Vec<Requirement>) {
        match test {
            Test::IsNull(null) => {
                if let Some(i) = self.slot(arg) {
                    out.push((i, if null { Value::NonNull } else { Value::Null }));
                }
            }
            Test::Boolean(condition) => self.boolean_input(arg, !condition, out, 0),
        }
    }

    pub(super) fn boolean_input(
        &self,
        node: Node<'_>,
        result: bool,
        out: &mut Vec<Requirement>,
        depth: usize,
    ) {
        if depth > 12 || out.len() >= 32 {
            return;
        }
        let n = bare(node);
        if let Some((i, null)) = self.guard(n) {
            out.push((
                i,
                if null == result {
                    Value::Null
                } else {
                    Value::NonNull
                },
            ));
        } else if n.kind() == "instanceof_expression"
            && result
            && let Some(i) = n.child_by_field_name("left").and_then(|n| self.slot(n))
        {
            out.push((i, Value::NonNull));
        } else if operator(n) == Some("!")
            && let Some(inner) = n.child_by_field_name("operand")
        {
            self.boolean_input(inner, !result, out, depth + 1);
        } else if matches!(
            (operator(n), result),
            (Some("&&"), true) | (Some("||"), false)
        ) {
            for field in ["left", "right"] {
                if let Some(child) = n.child_by_field_name(field) {
                    self.boolean_input(child, result, out, depth + 1);
                }
            }
        } else if let Some(effect) = self.checks.as_ref().and_then(|c| c.effects.get(&n.id())) {
            let given = if result { &effect.yes } else { &effect.no };
            out.extend(given.iter().copied().take(32 - out.len()));
        }
    }
}
