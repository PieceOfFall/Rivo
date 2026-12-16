//! Java operator facts used by both numeric promotion and integral constant
//! evaluation. Keep the operands only when parsing cannot fold the result.
use crate::Expr;
use serde::{Deserialize, Serialize};
use tree_sitter::Node;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Operation {
    pub operator: Operator,
    pub left: Expr,
    pub right: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Promotion {
    Sum,
    Numeric,
    Bitwise,
    Unary,
    Shift,
    Boolean,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Operator {
    Plus,
    Minus,
    Times,
    Divide,
    Remainder,
    And,
    Or,
    Xor,
    Left,
    Right,
    UnsignedRight,
    Negate,
    Positive,
    Complement,
    Boolean,
}

impl Operator {
    pub fn for_node(n: Node<'_>) -> Option<Self> {
        let op = n.child_by_field_name("operator")?.kind();
        Some(match (n.kind(), op) {
            ("binary_expression", "+") => Self::Plus,
            ("binary_expression", "-") => Self::Minus,
            ("binary_expression", "*") => Self::Times,
            ("binary_expression", "/") => Self::Divide,
            ("binary_expression", "%") => Self::Remainder,
            ("binary_expression", "&") => Self::And,
            ("binary_expression", "|") => Self::Or,
            ("binary_expression", "^") => Self::Xor,
            ("binary_expression", "<<") => Self::Left,
            ("binary_expression", ">>") => Self::Right,
            ("binary_expression", ">>>") => Self::UnsignedRight,
            ("unary_expression", "-") => Self::Negate,
            ("unary_expression", "+") => Self::Positive,
            ("unary_expression", "~") => Self::Complement,
            ("binary_expression", "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||")
            | ("unary_expression", "!") => Self::Boolean,
            _ => return None,
        })
    }

    pub fn promotion(self) -> Promotion {
        match self {
            Self::Plus => Promotion::Sum,
            Self::Minus | Self::Times | Self::Divide | Self::Remainder => Promotion::Numeric,
            Self::And | Self::Or | Self::Xor => Promotion::Bitwise,
            Self::Left | Self::Right | Self::UnsignedRight => Promotion::Shift,
            Self::Negate | Self::Positive | Self::Complement => Promotion::Unary,
            Self::Boolean => Promotion::Boolean,
        }
    }

    /// JLS 15.17–15.22, including two's complement overflow and masking
    /// the distance of int shifts to the low five bits.
    pub fn int_result(self, a: i32, b: i32) -> Option<i32> {
        Some(match self {
            Self::Plus => a.wrapping_add(b),
            Self::Minus => a.wrapping_sub(b),
            Self::Times => a.wrapping_mul(b),
            Self::Divide if b != 0 => a.wrapping_div(b),
            Self::Remainder if b != 0 => a.wrapping_rem(b),
            Self::And => a & b,
            Self::Or => a | b,
            Self::Xor => a ^ b,
            Self::Left => a.wrapping_shl(b as u32),
            Self::Right => a.wrapping_shr(b as u32),
            Self::UnsignedRight => (a as u32).wrapping_shr(b as u32) as i32,
            Self::Negate => a.wrapping_neg(),
            Self::Positive => a,
            Self::Complement => !a,
            _ => return None,
        })
    }
}
