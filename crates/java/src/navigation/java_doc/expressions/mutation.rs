//! IntelliJ's light-tree pass records writes before resolving the remaining
//! local references and (at most) one call. See docs/research/round10-returns.md.
use super::{Doc, Inference, InferredAnnotations, first_non_comment_child};
use crate::SymbolId;
use crate::documentation::NBSP;
use anyhow::Result;
use rivo_syntax::Kind;
use std::collections::HashSet;
use tree_sitter::{Node, Tree};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Mutation {
    #[default]
    Unknown,
    Pure,
    Receiver,
}

impl InferredAnnotations {
    pub(in crate::navigation::java_doc) fn contract_attributes(&self) -> Option<String> {
        let effect = match self.mutation {
            Mutation::Pure => Some("pure = true"),
            Mutation::Receiver => Some("mutates = \"this\""),
            Mutation::Unknown => None,
        };
        match (&self.contract, effect) {
            (Some(c), Some(e)) => Some(format!("(value = \"{c}\",{NBSP}{e})")),
            (Some(c), None) => Some(format!("(\"{c}\")")),
            (None, Some(e)) => Some(format!("({e})")),
            _ => None,
        }
    }
}

impl Doc<'_> {
    fn own_field(&self, owner: SymbolId, name: &str) -> Option<SymbolId> {
        self.db.named(name).iter().copied().find(|&candidate| {
            if candidate.file != owner.file {
                return false;
            }
            let symbol = self.db.symbol(candidate);
            symbol.owner == Some(owner.local) && matches!(symbol.kind, Kind::Field | Kind::Constant)
        })
    }

    pub(super) fn mutation(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        body: Node<'_>,
        inference: &mut Inference,
    ) -> Result<Mutation> {
        let Some(owner) = self.db.owner_type(id) else {
            return Ok(Mutation::Unknown);
        };
        let mut writes_this = false;
        let mut single_call = None;
        let mut arrays = HashSet::new();
        let mut aliases = HashSet::new();
        let mut stack = vec![body];
        let mut visits = 0;
        while let Some(node) = stack.pop() {
            visits += 1;
            if visits % 64 == 0 {
                self.budget.check()?;
            }
            match node.kind() {
                "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "lambda_expression" => continue,
                "class_body" => {
                    // InferenceVisitor.walkMethodBody descends into an
                    // anonymous initializer, but skips its fields and methods.
                    if node
                        .parent()
                        .is_some_and(|p| p.kind() == "object_creation_expression")
                    {
                        let mut cursor = node.walk();
                        stack.extend(
                            node.named_children(&mut cursor)
                                .filter(|n| matches!(n.kind(), "block" | "static_initializer")),
                        );
                    }
                    continue;
                }
                "variable_declarator" => {
                    if let Some(value) = node.child_by_field_name("value")
                        && value.kind() != "array_creation_expression"
                        && let Some(name) = node.child_by_field_name("name")
                    {
                        aliases.insert(name.start_byte());
                    }
                }
                "assignment_expression" | "update_expression" => {
                    let Some(place) = first_non_comment_child(node) else {
                        return Ok(Mutation::Unknown);
                    };
                    let name = match place.kind() {
                        "identifier" => Some(place),
                        "field_access"
                            if place
                                .child_by_field_name("object")
                                .is_some_and(|q| q.kind() == "this") =>
                        {
                            place.child_by_field_name("field")
                        }
                        _ => None,
                    };
                    // PurityInferenceVisitor consults the owning class' modifier
                    // table before adding a write to the list of deferred references.
                    if let Some(field) =
                        name.and_then(|name| self.own_field(owner, &text[name.byte_range()]))
                        && !self.db.symbol(field).has_flag("static")
                    {
                        writes_this = true;
                    } else if place.kind() == "identifier" {
                        let Some(local) = self.db.local_definition(
                            id,
                            place.start_byte() as u32,
                            &text[place.byte_range()],
                        ) else {
                            return Ok(Mutation::Unknown);
                        };
                        if local.parameter.is_none()
                            && node
                                .child_by_field_name("right")
                                .is_none_or(|v| v.kind() != "array_creation_expression")
                        {
                            aliases.insert(self.db.definition_span(local).start as usize);
                        }
                    } else if place.kind() == "array_access" {
                        let Some(array) = place
                            .child_by_field_name("array")
                            .filter(|n| n.kind() == "identifier")
                        else {
                            return Ok(Mutation::Unknown);
                        };
                        let Some(local) = self
                            .db
                            .local_definition(
                                id,
                                array.start_byte() as u32,
                                &text[array.byte_range()],
                            )
                            .filter(|d| d.parameter.is_none())
                        else {
                            return Ok(Mutation::Unknown);
                        };
                        arrays.insert(self.db.definition_span(local).start as usize);
                    } else {
                        return Ok(Mutation::Unknown);
                    }
                }
                "identifier" if unqualified_read(node) => {
                    let name = &text[node.byte_range()];
                    if self
                        .own_field(owner, name)
                        .is_some_and(|field| self.db.symbol(field).has_flag("volatile"))
                        && self
                            .db
                            .local_definition(id, node.start_byte() as u32, name)
                            .is_none()
                    {
                        return Ok(Mutation::Unknown);
                    }
                }
                "method_invocation" | "object_creation_expression" if single_call.is_some() => {
                    return Ok(Mutation::Unknown);
                }
                "method_invocation" | "object_creation_expression" => single_call = Some(node),
                _ => {}
            }
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor));
        }
        if !arrays.is_disjoint(&aliases) {
            return Ok(Mutation::Unknown);
        }
        if let Some(call) = single_call {
            let target = self.call_info(id, text, tree, call, inference)?;
            let current = call.kind() == "method_invocation"
                && call
                    .child_by_field_name("object")
                    .is_none_or(|q| q.kind() == "this");
            if target.recursive {
                if writes_this && !current {
                    return Ok(Mutation::Unknown);
                }
            } else {
                match target.mutation {
                    Mutation::Pure => {}
                    Mutation::Receiver if current => writes_this = true,
                    _ => return Ok(Mutation::Unknown),
                }
            }
        }
        Ok(if writes_this {
            Mutation::Receiver
        } else {
            Mutation::Pure
        })
    }
}

fn unqualified_read(identifier: Node<'_>) -> bool {
    let Some(parent) = identifier.parent() else {
        return false;
    };
    match parent.kind() {
        "field_access" | "method_invocation" => {
            parent.child_by_field_name("object") == Some(identifier)
        }
        "variable_declarator" => parent.child_by_field_name("value") == Some(identifier),
        _ => true,
    }
}
