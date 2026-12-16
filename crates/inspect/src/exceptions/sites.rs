use super::{Analysis, Effects, Node, children};
use anyhow::Result;
use rivo_java::RefId;
use rivo_syntax::{Lang, UseKind, expression};

impl Analysis<'_, '_> {
    pub(super) fn visit(&mut self, n: Node<'_>, effects: &mut Effects, depth: usize) -> Result<()> {
        if self.steps.is_multiple_of(256) {
            self.budget.check()?;
        }
        self.steps += 1;
        if depth > 80 || self.steps > 100_000 || effects.sites.len() >= 1000 {
            effects.unknown = true;
            return Ok(());
        }
        match n.kind() {
            "class_body" | "enum_body" | "interface_body" | "annotation_type_body" => return Ok(()),
            "try_statement" | "try_with_resources_statement" => {
                return self.attempt(n, effects, depth + 1);
            }
            "lambda_expression" => {
                let mut inner = Effects::default();
                if let Some(body) = n.child_by_field_name("body") {
                    self.visit(body, &mut inner, depth + 1)?;
                }
                self.deferred(inner, n.start_byte());
                return Ok(());
            }
            "method_reference" => {
                // A bound receiver is evaluated now, the member is called later.
                if let Some(member) = n.children(&mut n.walk()).filter(|c| !c.is_extra()).last() {
                    let mut inner = Effects::default();
                    if member.kind() == "new" {
                        let types = self.r.constructor_reference_exceptions(
                            self.owner,
                            member.start_byte() as u32,
                        );
                        self.record(&mut inner, member.start_byte(), types, None);
                    } else {
                        self.call(member, &mut inner);
                    }
                    self.deferred(inner, member.start_byte());
                }
            }
            "method_invocation" => {
                if let Some(name) = n.child_by_field_name("name") {
                    self.call(name, effects);
                }
            }
            "object_creation_expression" => {
                if let Some(ty) = n.child_by_field_name("type") {
                    self.call(ty, effects);
                }
            }
            "throw_statement" => {
                if let Some(value) = children(n).next() {
                    self.throw_value(n.start_byte(), value, effects);
                }
            }
            _ => {}
        }
        for child in children(n).filter(|c| c.named_child_count() > 0) {
            self.visit(child, effects, depth + 1)?;
        }
        Ok(())
    }

    fn deferred(&mut self, effects: Effects, start: usize) {
        if !effects.sites.is_empty()
            && let Some(allowed) = self.r.functional_exceptions(self.owner, start as u32)
        {
            self.finish(effects, &allowed);
        }
    }

    fn reference(&self, n: Node<'_>) -> Option<RefId> {
        let file = self.owner.file;
        let start = n.start_byte() as u32;
        if n.kind() == "identifier" {
            return self.r.db.reference_at(file, start);
        }
        let refs = &self.r.db.unit(file).refs;
        let first = refs.partition_point(|r| r.at.start < start);
        let i = refs[first..]
            .iter()
            .take_while(|r| r.at.end <= n.end_byte() as u32)
            .position(|r| r.kind == UseKind::New)?;
        Some(RefId {
            file,
            local: (first + i) as u32,
        })
    }

    fn call(&mut self, n: Node<'_>, effects: &mut Effects) {
        let Some(id) = self.reference(n) else {
            effects.unknown = true;
            return;
        };
        if !effects.evidence_needed && !self.r.may_throw_at(id) {
            return;
        }
        let types = self.r.call_exceptions(id);
        let before = effects.sites.len();
        self.record(effects, n.start_byte(), types, None);
        if let Some(site) = effects.sites.get_mut(before) {
            site.invocation = n.parent().map(|call| call.byte_range());
        }
    }

    fn throw_value(&mut self, at: usize, value: Node<'_>, effects: &mut Effects) {
        if value.kind() == "null_literal" {
            return;
        }
        if value.kind() == "identifier"
            && let Some((_, types)) = self
                .rethrows
                .iter()
                .rev()
                .find(|(name, _)| *name == self.raw(value))
        {
            self.record(effects, at, Some(types.clone()), None);
            return;
        }
        let expr = expression(Lang::Java, self.text, Some(value));
        let Some(ty) = self.r.thrown_value(self.owner, &expr) else {
            effects.unknown = true;
            return;
        };
        if self.check_type(crate::source::expression_anchor(value), &ty) {
            self.record(effects, at, Some(vec![ty]), None);
        } else {
            effects.unknown = true;
        }
    }
}
