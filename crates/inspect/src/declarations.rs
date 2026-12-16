//! Lexical declaration scopes. A source symbol can have the same named
//! owner as a member of a different anonymous class or local block.
use crate::{Collector, Severity, source::position};
use anyhow::Result;
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::{Kind, Symbol};
use std::collections::HashMap;
use tree_sitter::Node;

#[derive(Hash, PartialEq, Eq)]
struct Key<'a> {
    scope: usize,
    namespace: u8,
    name: &'a str,
    parameters: Vec<String>,
}

#[derive(Default)]
pub(super) struct Declarations<'a>(HashMap<Key<'a>, SymbolId>);

pub(super) fn declaration<'t>(root: Node<'t>, s: &Symbol) -> Option<Node<'t>> {
    let id = root.descendant_for_byte_range(s.at.start as usize, s.at.end as usize)?;
    let parent = id.parent()?;
    if parent.kind() == "variable_declarator" {
        parent.parent()
    } else {
        Some(parent)
    }
}

/// Local declarations in methods have precise lexical usage events. The
/// file-level fallback is still needed for initializer blocks and fields.
pub(super) fn flow_local(mut node: Node<'_>) -> bool {
    if node.kind() != "local_variable_declaration" {
        return false;
    }
    for _ in 0..96 {
        let Some(outer) = node.parent() else { break };
        match outer.kind() {
            "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration" => return true,
            "class_body" | "field_declaration" | "static_initializer" => break,
            _ => node = outer,
        }
    }
    false
}

fn owner(r: &Resolver<'_>, id: SymbolId, scope: Node<'_>, text: &str) -> String {
    if let Some(parent) = scope.parent() {
        if parent.kind() == "object_creation_expression"
            && let Some(ty) = parent.child_by_field_name("type")
        {
            let name = r.java_type_text(id, &text[ty.byte_range()]);
            return format!("Anonymous class derived from {name}");
        }
        if parent.parent().is_some_and(|p| p.kind() == "block")
            && let Some(name) = parent.child_by_field_name("name")
        {
            return text[name.byte_range()].to_owned();
        }
    }
    r.db.owner_type(id).map(|c| r.db.fqn(c)).unwrap_or_default()
}

impl<'a> Declarations<'a> {
    pub fn check(
        &mut self,
        report: &mut Collector<'_>,
        r: &Resolver<'a>,
        root: Option<Node<'_>>,
        id: SymbolId,
        text: &str,
    ) -> Result<()> {
        let s = r.db.symbol(id);
        let node = root.and_then(|t| declaration(t, s));
        let scope = node.and_then(|n| n.parent());
        let key = Key {
            scope: scope.map_or_else(|| s.owner.map_or(0, |n| n as usize + 1), |n| n.id()),
            namespace: if s.kind.is_type() {
                0
            } else if s.kind == Kind::Constructor {
                1
            } else if s.kind == Kind::Method {
                2
            } else {
                3
            },
            name: &s.name,
            parameters: if s.kind.callable() {
                r.erased_parameters(id)
            } else {
                vec![]
            },
        };
        let previous = *self.0.entry(key).or_insert(id);
        if previous == id {
            return Ok(());
        }
        let first = r.db.symbol(previous);
        let (Some(root), Some(scope), Some(node)) = (root, scope, node) else {
            report.add(
                position(s.at),
                Severity::Error,
                None,
                format!("'{}' is already defined", r.db.signature(id)),
            );
            return Ok(());
        };
        if s.kind.is_type() {
            let msg = format!("Duplicate class: '{}'", s.name);
            if scope.kind() != "block" {
                report.add(position(first.at), Severity::Error, None, msg.clone());
            }
            report.add(position(s.at), Severity::Error, None, msg);
        } else if s.kind.callable() {
            let Some(earlier) = declaration(root, first) else {
                return Ok(());
            };
            let first_at = report.lines.position(earlier.start_byte())?;
            let next_at = report.lines.position(node.start_byte())?;
            let a = r.db.short_signature(previous);
            let b = r.db.short_signature(id);
            let same = a.replace("...", "[]") == b.replace("...", "[]");
            let container = owner(r, id, scope, text);
            let duplicate =
                |signature: &str| format!("'{signature}' is already defined in '{container}'");
            if !same || !r.covariant_return(previous, id) {
                report.add(
                    first_at,
                    Severity::Error,
                    None,
                    format!("'{a}' clashes with '{b}'; both methods have same erasure"),
                );
            } else {
                report.add(first_at, Severity::Error, None, duplicate(&a));
            }
            if same {
                report.add(next_at, Severity::Error, None, duplicate(&b));
            }
        } else {
            report.add(
                position(s.at),
                Severity::Error,
                None,
                format!("Variable '{}' is already defined in the scope", s.name),
            );
        }
        Ok(())
    }
}
