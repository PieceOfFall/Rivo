//! Extract only value transfers. Type names, control dependencies and raw
//! literal text are not nodes in the graph.
mod calls;
mod setters;
mod values;

use super::{
    Analysis,
    graph::{Edge, Key, Place, Transition},
};
use anyhow::Result;
use rivo_java::{Definition, RefId, SymbolId};
use std::collections::BTreeMap;
use tree_sitter::Node;

struct Visitor<'a, 'b> {
    flow: &'a mut Analysis<'b>,
    file: u32,
    source: &'a str,
    versions: BTreeMap<Definition, Key>,
    conditional: usize,
    owner: Option<SymbolId>,
}
fn child<'a>(n: Node<'a>, kind: &str) -> Option<Node<'a>> {
    n.named_children(&mut n.walk()).find(|c| c.kind() == kind)
}
fn last(n: Node<'_>) -> Option<Node<'_>> {
    n.named_children(&mut n.walk())
        .filter(|n| !n.is_extra())
        .last()
}

pub(super) fn collect(file: u32, text: &str, flow: &mut Analysis<'_>) -> Result<()> {
    let tree = rivo_syntax::syntax_tree(flow.resolver.db.unit(file).lang, text, flow.budget)?;
    let mut v = Visitor {
        flow,
        file,
        source: text,
        versions: BTreeMap::new(),
        conditional: 0,
        owner: None,
    };
    v.visit(tree.root_node(), 0)?;
    Ok(())
}

impl Visitor<'_, '_> {
    fn site(&self, n: Node<'_>) -> Place {
        let p = n.start_position();
        let start = n.start_byte();
        Place {
            file: self.file,
            line: p.row as u32 + 1,
            column: self
                .source
                .get(start - p.column..start)
                .map_or(1, |s| s.encode_utf16().count() as u32 + 1),
        }
    }
    fn reference(&self, n: Node<'_>) -> Option<RefId> {
        self.flow
            .resolver
            .db
            .reference_at(self.file, n.start_byte() as u32)
    }
    fn declaration(&self, n: Node<'_>) -> Option<Definition> {
        self.flow
            .resolver
            .db
            .target(self.file, n.start_byte() as u32)
            .ok()
    }
    fn edge(
        &mut self,
        from: Key,
        to: Key,
        kind: &'static str,
        place: Place,
        transition: Transition,
    ) {
        self.flow.graph.push(Edge {
            from,
            to,
            kind,
            place,
            conditional: self.conditional > 0,
            transition,
        });
    }
    fn connect(&mut self, sources: Vec<Key>, to: Key, kind: &'static str, place: Place) {
        for from in sources {
            self.edge(from, to, kind, place, Transition::Local);
        }
    }
    fn visit(&mut self, n: Node<'_>, depth: usize) -> Result<Vec<Key>> {
        if n.is_extra() {
            return Ok(vec![]);
        }
        self.flow.budget.check()?;
        if depth > 128 {
            self.flow.graph.truncated = true;
            return Ok(vec![]);
        }
        let depth = depth + 1;
        match n.kind() {
            "method_declaration" | "constructor_declaration" | "function_declaration" => {
                let save = self.owner;
                self.owner = n
                    .child_by_field_name("name")
                    .and_then(|name| self.declaration(name))
                    .map(|d| d.symbol);
                if let Some(body) = n
                    .child_by_field_name("body")
                    .or_else(|| child(n, "function_body"))
                {
                    if body.kind() == "function_body" && child(body, "block").is_none() {
                        let values = self.visit(body, depth)?;
                        self.returned(body, values);
                    } else {
                        self.visit(body, depth)?;
                    }
                }
                self.owner = save;
                Ok(vec![])
            }
            "variable_declarator" | "property_declaration" => self.initialize(n, depth),
            "assignment_expression" | "assignment" => self.assign(n, depth),
            "method_invocation" | "call_expression" | "object_creation_expression" => {
                self.call(n, depth)
            }
            "return_statement" | "return_expression" => {
                if let Some(expr) = last(n) {
                    let values = self.visit(expr, depth)?;
                    self.returned(n, values);
                }
                Ok(vec![])
            }
            "identifier" => Ok(self.value(n).into_iter().collect()),
            "field_access" | "navigation_expression" => {
                if let Some(left) = n.named_child(0) {
                    self.visit(left, depth)?;
                }
                Ok(last(n)
                    .and_then(|last| self.value(last))
                    .into_iter()
                    .collect())
            }
            "lambda_expression" | "lambda_literal" | "anonymous_function" => {
                // A lambda return is not a return from the enclosing method.
                Ok(vec![])
            }
            "formal_parameters"
            | "type_arguments"
            | "type_parameters"
            | "user_type"
            | "modifiers"
            | "package_declaration"
            | "package_header"
            | "import_declaration"
            | "import"
            | "type_identifier" => Ok(vec![]),
            kind if kind.ends_with("_literal")
                || matches!(kind, "true" | "false" | "null" | "string_literal") =>
            {
                Ok(vec![Key::Literal(self.site(n))])
            }
            _ => {
                let branch = matches!(
                    n.kind(),
                    "if_statement"
                        | "if_expression"
                        | "for_statement"
                        | "while_statement"
                        | "enhanced_for_statement"
                        | "do_statement"
                        | "try_statement"
                        | "switch_expression"
                        | "when_expression"
                        | "ternary_expression"
                );
                if branch {
                    self.conditional += 1;
                }
                let mut values = vec![];
                for c in n.named_children(&mut n.walk()) {
                    if c.is_extra() {
                        continue;
                    }
                    let mut input = self.visit(c, depth)?;
                    if !matches!(
                        n.kind(),
                        "block" | "class_body" | "program" | "source_file" | "expression_statement"
                    ) {
                        values.append(&mut input);
                    }
                }
                if branch {
                    self.conditional -= 1;
                }
                values.sort_unstable();
                values.dedup();
                Ok(values)
            }
        }
    }
    fn returned(&mut self, n: Node<'_>, sources: Vec<Key>) {
        if let Some(owner) = self.owner {
            self.connect(sources, Key::Value(owner.into()), "return", self.site(n));
        }
    }
}
