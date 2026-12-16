//! A static initializer has no throws clause. An instance initializer
//! may propagate only what every constructor is permitted to throw.
use super::{Analysis, Effects, Node, children};
use anyhow::Result;
use rivo_syntax::{Lang, expression};

impl Analysis<'_, '_> {
    pub(super) fn class(&mut self, node: Node<'_>, body: Node<'_>) -> Result<()> {
        let mut instance = Effects::default();
        let mut statics = Effects::default();
        let mut declarations = Vec::new();
        for member in children(body) {
            match member.kind() {
                "constructor_declaration" => {
                    let owner = member.child_by_field_name("name").and_then(|name| {
                        self.r
                            .db
                            .target(self.owner.file, name.start_byte() as u32)
                            .ok()
                    });
                    declarations.push(
                        owner
                            .map(|d| self.r.declared_exceptions(d.symbol))
                            .unwrap_or_default(),
                    );
                }
                "static_initializer" => self.visit(member, &mut statics, 0)?,
                "block" => self.visit(member, &mut instance, 0)?,
                "field_declaration" | "constant_declaration" => {
                    let is_static = member.kind() == "constant_declaration"
                        || children(member)
                            .find(|c| c.kind() == "modifiers")
                            .is_some_and(|m| {
                                m.children(&mut m.walk()).any(|t| t.kind() == "static")
                            });
                    for field in children(member).filter(|c| c.kind() == "variable_declarator") {
                        if let Some(value) = field.child_by_field_name("value") {
                            self.visit(
                                value,
                                if is_static {
                                    &mut statics
                                } else {
                                    &mut instance
                                },
                                0,
                            )?;
                        }
                    }
                }
                _ => {}
            }
        }
        if declarations.is_empty() && node.child_by_field_name("superclass").is_some() {
            let types = self.r.delegate_exceptions(self.owner, false, &[]);
            self.record(&mut instance, node.start_byte(), types, None);
        }
        if !declarations.is_empty() {
            for site in &mut instance.sites {
                site.types.retain(|ty| {
                    declarations
                        .iter()
                        .any(|allowed| self.unhandled(ty, allowed))
                });
            }
        }
        self.finish(statics, &[]);
        self.finish(instance, &[]);
        Ok(())
    }

    pub(super) fn delegate(
        &mut self,
        constructor: Node<'_>,
        body: Node<'_>,
        effects: &mut Effects,
    ) {
        let mut inputs = vec![];
        let (at, current) = if let Some(call) =
            children(body).find(|c| c.kind() == "explicit_constructor_invocation")
        {
            if let Some(args) = call.child_by_field_name("arguments") {
                inputs
                    .extend(children(args).map(|arg| expression(Lang::Java, self.text, Some(arg))));
            }
            let Some(token) = call.child_by_field_name("constructor") else {
                return;
            };
            (token.start_byte(), token.kind() == "this")
        } else {
            let Some(name) = constructor.child_by_field_name("name") else {
                return;
            };
            (name.start_byte(), false)
        };
        let types = self.r.delegate_exceptions(self.owner, current, &inputs);
        self.record(effects, at, types, None);
    }
}
