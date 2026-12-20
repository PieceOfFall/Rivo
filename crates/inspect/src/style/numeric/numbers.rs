//! The literal-only mode deliberately accepts different syntax for zero
//! and all ones. Preserve the Java type for literal equality.
use crate::source::unparen;
use rivo_syntax::{Expr, Integral, Lang, Operator, expression};
use tree_sitter::Node;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Literal {
    Int(i32),
    Long(i64),
    Char(u16),
}

impl Literal {
    pub(super) fn value(self) -> i64 {
        match self {
            Self::Int(n) => n.into(),
            Self::Long(n) => n,
            Self::Char(n) => n.into(),
        }
    }
}

pub(super) fn integral_literal(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "decimal_integer_literal"
            | "hex_integer_literal"
            | "binary_integer_literal"
            | "octal_integer_literal"
            | "character_literal"
    )
}

pub(super) fn literal(node: Node<'_>, text: &str) -> Option<Literal> {
    if !integral_literal(node) {
        return None;
    }
    let raw = &text[node.byte_range()];
    if raw.ends_with(['l', 'L']) {
        return rivo_syntax::long_literal(raw).map(Literal::Long);
    }
    match expression(Lang::Java, text, Some(node)) {
        Expr::Integral(Integral::Int(n)) => Some(Literal::Int(n)),
        Expr::Integral(Integral::Char(n)) => Some(Literal::Char(n)),
        _ => None,
    }
}

// JavaPsiMathUtil permits parentheses around the expression, and a
// minus applied directly to a numeric literal. Character isn't a Number.
pub(super) fn number(node: Node<'_>, text: &str) -> Option<i64> {
    let node = unparen(node);
    if Operator::for_node(node) != Some(Operator::Negate) {
        return match literal(node, text)? {
            Literal::Char(_) => None,
            v => Some(v.value()),
        };
    }
    match literal(node.child_by_field_name("operand")?, text)? {
        Literal::Int(n) => Some(n.wrapping_neg().into()),
        Literal::Long(n) => Some(n.wrapping_neg()),
        Literal::Char(_) => None,
    }
}
