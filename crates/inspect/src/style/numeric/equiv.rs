//! The canonical PSI comparison strips parentheses, compares bound
//! declarations and checks receivers for instance members. Reusing a
//! repeated operation additionally needs evidence that the read is safe.
use super::{Context, numbers::literal, same_operation};
use crate::{calls, source::unparen};
use rivo_java::{Definition, RefId};
use rivo_syntax::{Kind, Operator};
use tree_sitter::Node;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Relation {
    Equal,
    Complement,
}

pub(super) fn complement(node: Node<'_>) -> Option<Node<'_>> {
    let node = unparen(node);
    if Operator::for_node(node) == Some(Operator::Complement) {
        node.child_by_field_name("operand")
    } else {
        None
    }
}

fn reference(node: Node<'_>) -> bool {
    matches!(node.kind(), "identifier" | "field_access")
}

fn field<'t>(node: Node<'t>, key: &str) -> Option<Node<'t>> {
    node.child_by_field_name(key)
}

impl Context<'_, '_> {
    pub(super) fn relation(&mut self, a: Node<'_>, b: Node<'_>) -> Option<Relation> {
        let left = complement(a);
        let right = complement(b);
        if !self.same_read(left.unwrap_or(a), right.unwrap_or(b), 0, &mut 256) {
            return None;
        }
        Some(if left.is_some() == right.is_some() {
            Relation::Equal
        } else {
            Relation::Complement
        })
    }

    fn same_read(&mut self, a: Node<'_>, b: Node<'_>, depth: u8, remaining: &mut u32) -> bool {
        if depth >= 32 || *remaining == 0 {
            return false;
        }
        *remaining -= 1;
        let (a, b) = (unparen(a), unparen(b));
        if let Some(value) = literal(a, self.text) {
            return literal(b, self.text) == Some(value);
        }
        if reference(a) && reference(b) {
            return self.same_reference(a, b, depth, remaining) == Some(true);
        }
        if a.kind() != b.kind() {
            return false;
        }
        let mut pair = |k1: &str, k2: &str| {
            field(a, k1).zip(field(b, k2)).is_some_and(|(x, y)| {
                self.same_read(x, y, depth + 1, remaining)
            })
        };
        match a.kind() {
            "this" | "super" => true,
            "array_access" => pair("array", "array") && pair("index", "index"),
            "unary_expression" => {
                Operator::for_node(a).is_some()
                    && Operator::for_node(a) == Operator::for_node(b)
                    && pair("operand", "operand")
            }
            "binary_expression" => {
                let (Some(op), Some(other)) = (field(a, "operator"), field(b, "operator")) else {
                    return false;
                };
                if op.kind() != other.kind() {
                    return false;
                }
                if pair("left", "left") && pair("right", "right") {
                    return true;
                }
                // PSI only reorders binary operands. A longer chain keeps
                // its original order even for a commutative operation.
                if !matches!(op.kind(), "+" | "*" | "&" | "|" | "^" | "==" | "!=")
                    || [a, b].into_iter().any(|group| {
                        field(group, "left").is_some_and(|n| {
                            n.kind() == "binary_expression" && same_operation(n, group)
                        })
                    })
                {
                    return false;
                }
                pair("left", "right") && pair("right", "left")
            }
            "cast_expression" => {
                pair("value", "value") && self.ty(a).is_some_and(|ty| self.ty(b) == Some(ty))
            }
            "method_invocation" => self.same_reference(a, b, depth, remaining) == Some(true),
            // Assignments, increments, allocations and calls of unknown
            // purity are not interchangeable with a single evaluation.
            _ => false,
        }
    }

    fn binding(&mut self, node: Node<'_>) -> Option<(RefId, Definition)> {
        let name = match node.kind() {
            "field_access" => node.child_by_field_name("field")?,
            "method_invocation" => node.child_by_field_name("name")?,
            "identifier" => node,
            _ => return None,
        };
        let site = self.r.db.reference_at(self.file, name.start_byte() as u32)?;
        Some((site, self.r.definition(site)?))
    }

    fn same_reference(
        &mut self,
        a: Node<'_>,
        b: Node<'_>,
        depth: u8,
        remaining: &mut u32,
    ) -> Option<bool> {
        let (site, first) = self.binding(a)?;
        let (other, second) = self.binding(b)?;
        if first != second {
            return Some(false);
        }
        let db = self.r.db;
        let declaration = db.symbol(first.symbol);
        if a.kind() == "method_invocation" {
            if calls::read_kind(db, first.symbol).is_none()
                || !db.reference(site).args.is_empty()
                || !db.reference(other).args.is_empty()
            {
                return Some(false);
            }
            // SideEffectChecker tests getters before treating exceptional
            // contracts as observable even on otherwise pure methods.
            if db.unit(first.symbol.file).returned_member(first.symbol.local).is_none()
                && ["assert", "check", "require"]
                    .iter()
                    .any(|s| declaration.name.starts_with(*s))
            {
                return Some(false);
            }
        }
        if first.parameter.is_some() || declaration.kind == Kind::Local {
            return Some(true);
        }
        let left = a.child_by_field_name("object").map(unparen);
        let right = b.child_by_field_name("object").map(unparen);
        if declaration.kind.is_type()
            || declaration.kind == Kind::Constant
            || declaration.has_flag("static")
        {
            // Static binding ignores the qualifier, but dropping a receiver
            // call or update could still remove an observable effect.
            return Some(right.is_none_or(|n| self.same_read(n, n, depth + 1, remaining)));
        }
        Some(match (left, right) {
            (None, None) => true,
            (Some(q), None) | (None, Some(q)) if matches!(q.kind(), "this" | "super") => {
                let owner = db.unit(self.file).enclosing_type(db.reference(site).owner())?;
                let member = db.owner_type(first.symbol)?;
                member.file == self.file && member.local as usize == owner
            }
            (Some(x), Some(y)) => self.same_read(x, y, depth + 1, remaining),
            _ => false,
        })
    }
}
