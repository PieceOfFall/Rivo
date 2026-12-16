//! Respect the indexed hierarchy and preserve the JVM surface for Java callers.
use super::*;

pub(super) struct Shape {
    pub open: bool,
    pub singleton: bool,
}

impl Writer<'_> {
    pub(super) fn shape(&mut self, n: Node<'_>, body: Node<'_>) -> Result<Shape> {
        let mut shape = Shape {
            open: n.kind() == "class_declaration" && !modifier(n, "final"),
            singleton: false,
        };
        // Keep extension points for nested types and annotated classes.
        // A framework proxy may subclass a class without an explicit use.
        if n.kind() != "class_declaration" || n.parent().is_none_or(|p| p.kind() != "program") {
            return Ok(shape);
        }
        let Some(info) = self.layout.classes.get(self.name(n)?) else {
            return Ok(shape);
        };
        let annotated = child(n, "modifiers").is_some_and(|m| m.named_child_count() != 0);
        let methods = named(body)
            .into_iter()
            .filter(|m| m.kind() == "method_declaration")
            .collect::<Vec<_>>();
        ensure!(
            methods.len() == info.methods.len(),
            "Cannot match all methods of {} to the source index",
            self.name(n)?
        );
        for (method, (name, dispatch)) in methods.into_iter().zip(&info.methods) {
            ensure!(
                self.name(method)? == name,
                "Method declarations changed during conversion"
            );
            let mut dispatch = *dispatch;
            dispatch.open |= annotated;
            self.dispatch.insert(method.start_byte(), dispatch);
        }
        shape.open &= info.inherited || annotated;
        shape.singleton = !annotated
            && !info.inherited
            && !info.referenced
            && !modifier(n, "abstract")
            && n.child_by_field_name("superclass").is_none()
            && n.child_by_field_name("interfaces").is_none()
            && child(n, "type_parameters").is_none()
            && self.static_only(body);
        Ok(shape)
    }

    fn static_only(&self, body: Node<'_>) -> bool {
        let mut found = false;
        for m in named(body) {
            match m.kind() {
                "constructor_declaration"
                    if m.child_by_field_name("parameters")
                        .is_some_and(|p| p.named_child_count() == 0)
                        && m.child_by_field_name("body")
                            .is_some_and(|b| b.named_child_count() == 0)
                        && child(m, "modifiers").is_none_or(|a| a.named_child_count() == 0)
                        && child(m, "throws").is_none() => {}
                "method_declaration" | "field_declaration"
                    if modifier(m, "static")
                        && !modifier(m, "synchronized")
                        && !modifier(m, "protected")
                        && !self.name(m).is_ok_and(|name| name == "main")
                        && child(m, "modifiers").is_none_or(|a| a.named_child_count() == 0) =>
                {
                    found = true
                }
                _ if comment(m) => {}
                _ => return false,
            }
        }
        found
    }

    pub(super) fn virtual_method(&self, method: Node<'_>) -> bool {
        self.dispatch
            .get(&method.start_byte())
            .is_some_and(|d| d.open || d.overrides)
    }
}
