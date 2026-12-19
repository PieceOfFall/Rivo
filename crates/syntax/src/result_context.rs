//! Whether Java requires the value of a call. A functional expression
//! depends on the selected target type, which the parser cannot decide.
use tree_sitter::Node;

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum ResultContext {
    Value,
    Discarded,
    Functional(u32),
}

impl ResultContext {
    /// The PsiExpressionStatement surrounding a switch rule is also
    /// present when the rule supplies a value to a switch expression.
    pub fn call(mut call: Node<'_>) -> Self {
        while let Some(parent) = call.parent() {
            return match parent.kind() {
                "parenthesized_expression" => {
                    call = parent;
                    continue;
                }
                "expression_statement" => {
                    if let Some(rule) = parent.parent().filter(|n| n.kind() == "switch_rule")
                        && let Some(switch) = rule.parent().and_then(|block| block.parent())
                        && !switch_statement(switch)
                    {
                        Self::Value
                    } else {
                        Self::Discarded
                    }
                }
                // PsiExpressionListStatement in the initializer or update.
                // The grammar flattens comma-separated lists under the for.
                "for_statement" if parent.child_by_field_name("condition") != Some(call) => {
                    Self::Discarded
                }
                "lambda_expression" => Self::Functional(parent.start_byte() as u32),
                _ => Self::Value,
            };
        }
        Self::Value
    }
}
pub fn switch_statement(switch: Node<'_>) -> bool {
    // The same syntax is also legal as a standalone switch statement.
    switch.parent().is_some_and(|n| {
        matches!(
            n.kind(),
            "block"
                | "constructor_body"
                | "switch_block_statement_group"
                | "switch_rule"
                | "labeled_statement"
                | "if_statement"
                | "while_statement"
                | "for_statement"
                | "enhanced_for_statement"
                | "do_statement"
        ) && n.child_by_field_name("condition") != Some(switch)
            && n.child_by_field_name("value") != Some(switch)
    })
}
