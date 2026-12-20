//! Java method-body fingerprints for the duplicate inspection. These are
//! syntax facts. File eligibility and occurrence counts depend on the project.
mod windows;

use anyhow::Result;
use rivo_core::Budget;
use serde::{Deserialize, Serialize};
use tree_sitter::Node;
use windows::Fragments;

/// Parent zero denotes a complete node. Otherwise the run covers the inclusive
/// child indices first..=last. The prefix weight allows merging in constant time.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Fragment {
    pub key: u32,
    pub start: u32,
    pub end: u32,
    pub weight: u32,
    pub prefix: u32,
    pub parent: u32,
    pub first: u32,
    pub last: u32,
}

#[derive(Clone, Copy)]
struct Child {
    hash: i64,
    weight: u32,
    start: u32,
    end: u32,
    edge: bool,
}

fn fold(hash: i64, next: i64) -> i64 {
    hash.wrapping_mul(37).wrapping_add(next)
}

fn text_hash(s: &str) -> i64 {
    s.encode_utf16()
        .fold(0i32, |h, ch| h.wrapping_mul(31).wrapping_add(ch as i32)) as i64
}

fn token(kind: &str, text: &str, parent: &str, field: Option<&str>) -> Child {
    let preserved = match kind {
        "identifier" => match (parent, field) {
            ("method_invocation", Some("name")) | ("field_access", Some("field")) => true,
            ("method_invocation" | "field_access", Some("object")) => {
                text.starts_with(char::is_uppercase)
            }
            _ => false,
        },
        "type_identifier" | "true" | "false" => true,
        _ => kind.ends_with("_literal"),
    };
    let hash = if preserved {
        text_hash(text)
    } else {
        // Other leaves are identified by token type, independent of spelling.
        37 * text_hash(kind) + text_hash("JAVA")
    };
    let trivial = matches!(kind, "(" | ")" | "." | "," | "[" | "]" | "+" | "=");
    Child {
        hash,
        weight: u32::from(!trivial),
        start: 0,
        end: 0,
        edge: matches!(kind, "||" | "&&" | "+" | "*"),
    }
}

fn normalized(children: &[Child], operator: &str) -> i64 {
    if let [a, sign, b] = children {
        match operator {
            "==" | "!=" | "+" | "*" | "&&" | "||" => {
                let mut terms = [a.hash, sign.hash, b.hash];
                terms.sort_unstable();
                return terms.into_iter().fold(0, fold);
            }
            ">" | ">=" => return fold(fold(a.hash, b.hash), text_hash(operator)),
            "<" | "<=" => {
                return fold(
                    fold(b.hash, a.hash),
                    text_hash(if operator == "<" { ">" } else { ">=" }),
                );
            }
            _ => {}
        }
    }
    children.iter().fold(0, |h, child| fold(h, child.hash))
}

fn precedence(op: &str) -> u8 {
    match op {
        "*" | "/" | "%" => 1,
        "+" | "-" => 2,
        "<<" | ">>" | ">>>" => 3,
        ">" | ">=" | "<" | "<=" => 4,
        "==" | "!=" => 5,
        "&" => 6,
        "^" => 7,
        "|" => 8,
        "&&" => 9,
        "||" => 10,
        _ => 0,
    }
}

struct Frame {
    base: usize,
    kind: &'static str,
    operator: &'static str,
}

#[derive(Default)]
pub(crate) struct Collector {
    through: usize,
    parents: Vec<Frame>,
    values: Vec<Child>,
    fragments: Fragments,
}

impl Collector {
    pub(crate) fn finish(self) -> Box<[Fragment]> {
        self.fragments.items.into_boxed_slice()
    }

    pub(crate) fn method(
        &mut self,
        method: Node<'_>,
        class: &str,
        source: &str,
        budget: &Budget,
    ) -> Result<()> {
        if method.start_byte() < self.through {
            return Ok(());
        }
        self.through = method.end_byte();
        let Some(name) = method
            .child_by_field_name("name")
            .and_then(|n| source.get(n.byte_range()))
        else {
            return Ok(());
        };
        if name == class || matches!(name, "equals" | "hashCode") {
            return Ok(());
        }
        let Some(body) = method.child_by_field_name("body") else {
            return Ok(());
        };
        self.collect(body, source, budget)
    }

    // One postorder traversal with a shared stack for children, including
    // unnamed operator tokens. Deep expressions never use the native stack.
    fn collect(&mut self, body: Node<'_>, source: &str, budget: &Budget) -> Result<()> {
        let mut cursor = body.walk();
        let mut visits = 0usize;
        self.values.clear();
        'visit: loop {
            visits += 1;
            if visits.is_multiple_of(512) {
                budget.check()?;
            }
            let node = cursor.node();
            let kind = node.kind();
            if !node.is_missing()
                && !node.byte_range().is_empty()
                && !matches!(kind, "line_comment" | "block_comment" | ";" | "{" | "}")
            {
                if !matches!(kind, "string_literal" | "character_literal")
                    && cursor.goto_first_child()
                {
                    let operator = if kind == "binary_expression" {
                        node.child_by_field_name("operator")
                            .map_or("", |op| op.kind())
                    } else {
                        ""
                    };
                    self.parents.push(Frame {
                        base: self.values.len(),
                        kind,
                        operator,
                    });
                    continue;
                }
                let parent = self.parents.last().map_or("", |p| p.kind);
                let mut leaf = token(
                    kind,
                    source.get(node.byte_range()).unwrap_or_default(),
                    parent,
                    if kind == "identifier" {
                        cursor.field_name()
                    } else {
                        None
                    },
                );
                leaf.start = node.start_byte() as u32;
                leaf.end = node.end_byte() as u32;
                if parent == "block" {
                    leaf.weight = 3;
                }
                if kind == ":"
                    && parent == "switch_block_statement_group"
                    && self
                        .parents
                        .last()
                        .is_some_and(|frame| frame.base < self.values.len())
                    && let Some(label) = self.values.last_mut()
                {
                    // The colon closes SWITCH_LABEL_STATEMENT.
                    label.end = leaf.end;
                    label.hash = fold(label.hash, leaf.hash);
                    label.weight += leaf.weight;
                } else {
                    self.values.push(leaf);
                }
            }
            loop {
                if cursor.goto_next_sibling() {
                    continue 'visit;
                }
                if !cursor.goto_parent() {
                    return Ok(());
                }
                self.close(cursor.node());
            }
        }
    }

    fn close(&mut self, node: Node<'_>) {
        let frame = self.parents.pop().expect("each parent has an open frame");
        let parent = self.parents.last();
        // A colon label and each following statement are direct children of
        // one Java code block. Only arrow rules contain their own body.
        if frame.kind == "switch_block_statement_group" {
            return;
        }
        let binary = frame.kind == "binary_expression";
        if binary
            && parent.is_some_and(|p| {
                p.kind == "binary_expression"
                    && precedence(frame.operator) == precedence(p.operator)
            })
        {
            // Java PSI flattens this chain into a single polyadic node.
            return;
        }
        let children = &self.values[frame.base..];
        let weight = children.iter().map(|n| n.weight).sum::<u32>()
            + if parent.is_some_and(|p| {
                matches!(
                    p.kind,
                    "block" | "switch_block" | "switch_block_statement_group"
                )
            }) {
                3
            } else {
                0
            };
        let item = Child {
            hash: normalized(children, frame.operator),
            weight,
            start: node.start_byte() as u32,
            end: node.end_byte() as u32,
            edge: false,
        };
        let ignored = matches!(
            frame.kind,
            "block"
                | "switch_block"
                | "argument_list"
                | "formal_parameters"
                | "type_parameters"
                | "switch_label"
        );
        self.fragments.record(
            item,
            children,
            ignored,
            frame.kind == "block"
                || (binary && children.len() > 3)
                || (frame.kind == "switch_block"
                    && node
                        .parent()
                        .is_some_and(|switch| !crate::switch_statement(switch))),
        );
        self.values.truncate(frame.base);
        self.values.push(item);
    }
}
