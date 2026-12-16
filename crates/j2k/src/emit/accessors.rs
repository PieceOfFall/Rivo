//! Only fold accessors whose bodies have the exact semantics of a property.
//! A computed setter also requires that no other method writes the field
//! directly, since Kotlin routes such writes through the setter.
use super::*;

impl<'a> Writer<'a> {
    pub(super) fn backing_field(&self, node: Node<'_>, name: &str) -> bool {
        match node.kind() {
            "identifier" => self.text(node) == name,
            "field_access" => {
                node.child_by_field_name("object")
                    .is_some_and(|t| t.kind() == "this")
                    && node
                        .child_by_field_name("field")
                        .is_some_and(|n| self.text(n) == name)
            }
            _ => false,
        }
    }

    pub(super) fn field_written(
        &self,
        body: Node<'_>,
        name: &str,
        except: Option<usize>,
    ) -> Result<bool> {
        let mut nodes = vec![body];
        let mut steps = 0;
        while let Some(n) = nodes.pop() {
            steps += 1;
            if steps % 256 == 0 {
                self.budget.check()?;
            }
            if Some(n.start_byte()) == except {
                continue;
            }
            let target = match n.kind() {
                "assignment_expression" => n.child_by_field_name("left"),
                "update_expression" => n.named_child(0),
                _ => None,
            };
            if let Some(mut target) = target {
                while target.kind() == "parenthesized_expression" {
                    target = first(target)?;
                }
                if self.setter_ends.contains(&target.end_byte()) {
                    continue;
                }
                if self.backing_field(target, name)
                    || (target.kind() == "field_access"
                        && self.text(field(target, "field")?) == name)
                {
                    return Ok(true);
                }
            }
            nodes.extend(named(n));
        }
        Ok(false)
    }

    fn plain_accessor<'t>(&self, method: Node<'t>, ty: &str, arity: usize) -> Option<Node<'t>> {
        if !modifier(method, "public")
            || modifier(method, "static")
            || modifier(method, "synchronized")
            || child(method, "modifiers").is_some_and(|n| n.named_child_count() != 0)
            || child(method, "throws").is_some()
            || child(method, "type_parameters").is_some()
            || self.text(method.child_by_field_name("type")?) != ty
            || method
                .child_by_field_name("parameters")?
                .named_child_count()
                != arity
        {
            return None;
        }
        let body = method.child_by_field_name("body")?;
        if body.named_child_count() != 1 {
            return None;
        }
        body.named_child(0)
    }

    pub(super) fn getter(&self, method: Node<'_>, name: &str, ty: &str) -> bool {
        self.plain_accessor(method, ty, 0)
            .filter(|stmt| stmt.kind() == "return_statement")
            .and_then(|stmt| stmt.named_child(0))
            .is_some_and(|value| self.backing_field(value, name))
    }

    pub(super) fn setter<'t>(
        &self,
        method: Node<'t>,
        name: &str,
        ty: &str,
    ) -> Option<(&'a str, Node<'t>)> {
        let stmt = self.plain_accessor(method, "void", 1)?;
        let value = stmt.named_child(0)?;
        if stmt.kind() != "expression_statement"
            || value.kind() != "assignment_expression"
            || value.child_by_field_name("operator")?.kind() != "="
        {
            return None;
        }
        let param = method.child_by_field_name("parameters")?.named_child(0)?;
        let left = value.child_by_field_name("left")?;
        let arg = self.name(param).ok()?;
        if self.text(param.child_by_field_name("type")?) != ty
            || child(param, "modifiers").is_some_and(|n| n.named_child_count() != 0)
            || !self.backing_field(left, name)
            || (left.kind() == "identifier" && arg == name)
        {
            return None;
        }
        Some((arg, value.child_by_field_name("right")?))
    }

    /// Allow a pure numeric bound with no calls back into the bean. Keep a
    /// qualified name if a local overload could hide the imported function.
    pub(super) fn bounded_value(
        &self,
        value: Node<'_>,
        param: &str,
        ty: &str,
    ) -> Option<(String, String)> {
        if !matches!(ty, "int" | "long" | "float" | "double")
            || value.kind() != "method_invocation"
            || !self.standard_math(value.child_by_field_name("object")?)
        {
            return None;
        }
        let op = self.name(value).ok()?;
        if !matches!(op, "max" | "min") {
            return None;
        }
        let args = value.child_by_field_name("arguments")?;
        let [a, b]: [Node<'_>; 2] = named(args).try_into().ok()?;
        let number = |n: Node<'_>| {
            matches!(
                n.kind(),
                "decimal_integer_literal" | "decimal_floating_point_literal"
            )
        };
        if !((self.text(a) == param && number(b)) || (self.text(b) == param && number(a))) {
            return None;
        }
        Some((op.to_owned(), self.arguments(args).ok()?))
    }
}
