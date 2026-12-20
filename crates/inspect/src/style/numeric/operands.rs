//! Expose a single left-associated operation as its PSI operands. Retain
//! the original byte ranges for replacement text and sibling comments.
use super::same_operation;
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::Operator;
use tree_sitter::Node;

#[derive(Clone, Copy)]
struct Operand<'t> {
    node: Node<'t>,
    // The binary node joining this operand to its predecessors.
    join: Option<Node<'t>>,
}

pub(super) struct Group<'t> {
    node: Node<'t>,
    items: Vec<Operand<'t>>,
    pub op: Operator,
}

impl<'t> Group<'t> {
    pub fn from_root(node: Node<'t>, budget: &Budget) -> Result<Option<Self>> {
        let Some(op) = Operator::for_node(node) else {
            return Ok(None);
        };
        if !matches!(
            op,
            Operator::And | Operator::Or | Operator::Xor | Operator::Left
                | Operator::Right | Operator::UnsignedRight
        ) || node.has_error()
            || node.parent().is_some_and(|p| same_operation(node, p))
        {
            return Ok(None);
        }
        let mut items = Vec::new();
        let mut current = node;
        loop {
            if items.len() % 256 == 0 {
                budget.check()?;
            }
            let (Some(left), Some(right)) = (
                current.child_by_field_name("left"),
                current.child_by_field_name("right"),
            ) else {
                return Ok(None);
            };
            items.push(Operand {
                node: right,
                join: Some(current),
            });
            if left.kind() != "binary_expression" || !same_operation(left, current) {
                items.push(Operand {
                    node: left,
                    join: None,
                });
                break;
            }
            current = left;
        }
        items.reverse();
        Ok(Some(Self { node, items, op }))
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn at(&self, i: usize) -> Node<'t> {
        self.items[i].node
    }

    pub fn without(&self, text: &str, i: usize) -> Option<String> {
        let last = i + 1 == self.len();
        let index = if last { i } else { i + 1 };
        let op = self.items[index].join?.child_by_field_name("operator")?;
        let (from, to) = if last {
            (op.start_byte(), self.at(i).end_byte())
        } else {
            (self.at(i).start_byte(), op.end_byte())
        };
        Some(self.replace(text, from, to, "").trim().to_owned())
    }

    pub fn splice(&self, text: &str, first: usize, last: usize, value: &str) -> String {
        self.replace(text, self.at(first).start_byte(), self.at(last).end_byte(), value)
    }

    fn replace(&self, text: &str, from: usize, to: usize, value: &str) -> String {
        let mut result = text[self.node.start_byte()..from].to_owned();
        result.push_str(value);
        // Comments inside a removed operand are not direct PSI siblings.
        if !result.is_empty() && text[from..to].contains('/') {
            for join in self.items.iter().filter_map(|item| item.join) {
                for comment in join.named_children(&mut join.walk()).filter(|n| {
                    matches!(n.kind(), "line_comment" | "block_comment")
                        && from <= n.start_byte()
                        && n.end_byte() <= to
                }) {
                    result.push_str(&text[comment.byte_range()]);
                }
            }
        }
        result.push_str(&text[to..self.node.end_byte()]);
        result
    }
}
