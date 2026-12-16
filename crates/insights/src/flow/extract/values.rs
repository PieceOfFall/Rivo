use super::{Key, Transition, Visitor, child, last};
use anyhow::Result;
use rivo_syntax::Kind;
use tree_sitter::Node;

impl Visitor<'_, '_> {
    pub(super) fn value(&mut self, n: Node<'_>) -> Option<Key> {
        let id = self.reference(n)?;
        let d = self.flow.resolver.definition(id)?;
        if self.flow.resolver.db.symbol(d.symbol).kind.is_type() && d.parameter.is_none() {
            return None;
        }
        let key = self.versions.get(&d).copied().unwrap_or(Key::Value(d));
        self.flow.graph.reads.insert(id, key);
        Some(key)
    }
    pub(super) fn initialize(&mut self, n: Node<'_>, depth: usize) -> Result<Vec<Key>> {
        let name = n
            .child_by_field_name("name")
            .or_else(|| child(n, "variable_declaration").and_then(|v| child(v, "identifier")));
        let value = n.child_by_field_name("value").or_else(|| {
            (n.kind() == "property_declaration"
                && n.children(&mut n.walk()).any(|t| t.kind() == "="))
            .then(|| last(n))
            .flatten()
        });
        if let Some(expr) = value {
            let values = self.visit(expr, depth)?;
            if let Some(d) = name.and_then(|n| self.declaration(n)) {
                self.connect(values, Key::Value(d), "initialize", self.site(expr));
            }
        }
        Ok(vec![])
    }
    pub(super) fn assign(&mut self, n: Node<'_>, depth: usize) -> Result<Vec<Key>> {
        let Some(left) = n.child_by_field_name("left") else {
            return Ok(vec![]);
        };
        let Some(right) = n.child_by_field_name("right") else {
            return Ok(vec![]);
        };
        let values = self.visit(right, depth)?;
        let target = match left.kind() {
            "identifier" => Some(left),
            "field_access" | "navigation_expression" => last(left),
            _ => None,
        };
        let Some(id) = target.and_then(|n| self.reference(n)) else {
            return Ok(values);
        };
        let Some(d) = self.flow.resolver.definition(id) else {
            return Ok(values);
        };
        let pos = self.site(left);
        let kind = self.flow.resolver.db.symbol(d.symbol).kind;
        let current = self.versions.get(&d).copied().unwrap_or(Key::Value(d));
        let local = d.parameter.is_some() || kind == Kind::Local;
        let next = if local {
            Key::Write(d, pos)
        } else {
            Key::Value(d)
        };
        self.connect(values, next, "assign", pos);
        let compound = n
            .child_by_field_name("operator")
            .is_some_and(|op| op.kind() != "=");
        if local && (self.conditional > 0 || compound) {
            let kind = if compound { "compound" } else { "alternative" };
            self.edge(current, next, kind, pos, Transition::Local);
        }
        if local {
            self.versions.insert(d, next);
        }
        self.flow.graph.reads.insert(id, next);
        Ok(vec![next])
    }
}
