//! Observe the same loop inputs that widen null facts. This analysis only
//! emits hints. It never changes reachability or definite assignment.
use super::{Flow, Node, children};

pub(super) const UNCHANGED: &str = "LoopConditionNotUpdatedInsideLoop";
pub(super) const INFINITE: &str = "InfiniteLoopStatement";

#[derive(Default)]
pub(super) struct Inputs<'tree> {
    reads: Vec<Node<'tree>>,
    possible_return: bool,
    explicit_true: bool,
}

impl<'tree> Inputs<'tree> {
    pub(super) fn new(flow: &Flow<'_>, test: Option<Node<'tree>>, known: Option<bool>) -> Self {
        let mut result = Self::default();
        if let Some(test) = test
            && flow.checks.is_some()
        {
            result.explicit_true = known == Some(true);
            if known.is_none() && !result.collect(flow, test, 0) {
                result.reads.clear();
            }
        }
        result
    }

    // Reject an entire condition when any operand may vary independently.
    // A size query, an array cell or a field can change even if its base does not.
    fn collect(&mut self, flow: &Flow<'_>, n: Node<'tree>, depth: usize) -> bool {
        if depth > 24 || n.byte_range().len() > 1024 || self.reads.len() >= 16 {
            return false;
        }
        match n.kind() {
            "identifier" => {
                let name = flow.raw(n);
                if flow.lookup(name, n.start_byte()).is_none() {
                    return false;
                }
                if !self.reads.iter().any(|m| flow.raw(*m) == name) {
                    self.reads.push(n);
                }
                true
            }
            "binary_expression" | "unary_expression" | "parenthesized_expression" => {
                children(n).all(|operand| self.collect(flow, operand, depth + 1))
            }
            "field_access" => {
                let Some(base) = n.child_by_field_name("object") else {
                    return false;
                };
                n.child_by_field_name("field")
                    .is_some_and(|f| flow.raw(f) == "length")
                    && flow
                        .lookup(flow.raw(base), base.start_byte())
                        .is_some_and(|s| flow.locals[s].ty.trim_end().ends_with("[]"))
                    && self.collect(flow, base, depth + 1)
            }
            "true"
            | "false"
            | "null_literal"
            | "character_literal"
            | "string_literal"
            | "decimal_integer_literal"
            | "hex_integer_literal"
            | "binary_integer_literal"
            | "octal_integer_literal"
            | "decimal_floating_point_literal" => true,
            _ => false,
        }
    }

    pub(super) fn needs_body(&self) -> bool {
        self.explicit_true || !self.reads.is_empty()
    }

    pub(super) fn observe(&mut self, text: &str, node: Node<'_>, target: Option<Node<'_>>) {
        if node.kind() == "return_statement" {
            self.possible_return = true;
        }
        if self.reads.is_empty() {
            return;
        }
        let Some(mut target) = target else { return };
        for _ in 0..24 {
            target = match target.kind() {
                "identifier" => {
                    if self
                        .reads
                        .iter()
                        .any(|id| text[id.byte_range()] == text[target.byte_range()])
                    {
                        self.reads.clear();
                    }
                    return;
                }
                "array_access" => target.child_by_field_name("array"),
                "parenthesized_expression" => children(target).next(),
                _ => return,
            }
            .unwrap_or(target);
        }
        self.reads.clear();
    }

    pub(super) fn finish(&self, flow: &mut Flow<'_>, node: Node<'_>, breaks: bool) {
        if !flow.path.open {
            return;
        }
        if self.explicit_true
            && !self.possible_return
            && !breaks
            && let Some(name) = keyword(node)
        {
            flow.warn(
                node,
                INFINITE,
                format!("'{name}' statement cannot complete without throwing an exception"),
            );
        }
        for &id in &self.reads {
            let name = flow.raw(id);
            flow.warn(
                id,
                UNCHANGED,
                format!("Variable '{name}' is not updated inside loop"),
            );
        }
    }
}

pub(super) fn keyword(node: Node<'_>) -> Option<&'static str> {
    match node.kind() {
        "for_statement" => Some("for"),
        "while_statement" => Some("while"),
        "do_statement" => Some("do"),
        _ => None,
    }
}
