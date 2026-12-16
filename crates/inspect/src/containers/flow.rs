//! Forward facts about local containers. A conditional write invalidates
//! emptiness, a guaranteed clear restores it. Only retain facts shared by
//! all paths which can reach the next statement.
use super::{
    access::{Action, Usage},
    facts,
    origin::{Origin, Seed},
};
use crate::{Collector, flow::children};
use anyhow::Result;
use tree_sitter::Node;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Empty,
    Unknown,
    Escaped,
    Terminated,
}

impl State {
    fn join(self, other: Self) -> Self {
        use State::*;
        match (self, other) {
            (Terminated, state) | (state, Terminated) => state,
            (Escaped, _) | (_, Escaped) => Escaped,
            (Empty, Empty) => Empty,
            _ => Unknown,
        }
    }
}

#[derive(PartialEq)]
enum Effect {
    Clear,
    Preserve,
    Populate,
    Escape,
}

fn effect(usage: Usage<'_>, text: &str) -> Effect {
    match usage.action {
        Action::Iterate | Action::Copy | Action::Print => return Effect::Preserve,
        Action::Utility => return Effect::Populate,
        Action::Replace => return Effect::Clear,
        Action::Escape => return Effect::Escape,
        Action::Method { .. } => {}
    }
    match usage.name(text) {
        Some("clear") => Effect::Clear,
        Some(
            "add" | "addAll" | "addFirst" | "addLast" | "put" | "putAll" | "putIfAbsent" | "push"
            | "offer" | "offerFirst" | "offerLast" | "compute" | "computeIfAbsent" | "merge",
        ) => Effect::Populate,
        Some(
            "remove" | "removeAll" | "removeIf" | "retainAll" | "replace" | "replaceAll" | "sort"
            | "forEach" | "get" | "contains" | "containsKey" | "containsValue" | "containsAll"
            | "getOrDefault" | "isEmpty" | "size" | "toArray" | "toString" | "indexOf"
            | "lastIndexOf" | "stream" | "parallelStream" | "iterator" | "set" | "computeIfPresent"
            | "peek" | "poll",
        ) => Effect::Preserve,
        _ => Effect::Escape,
    }
}

pub(super) fn check(
    report: &mut Collector<'_>,
    text: &str,
    origin: Origin,
    block: Node<'_>,
    uses: &[Usage<'_>],
) -> Result<()> {
    let state = if origin.seed == Seed::Copied {
        State::Unknown
    } else {
        State::Empty
    };
    Pass {
        report,
        text,
        origin,
        scope: block,
    }
    .visit(block, uses, state, 0)?;
    Ok(())
}

struct Pass<'a, 'b, 't> {
    scope: Node<'t>,
    report: &'a mut Collector<'b>,
    text: &'a str,
    origin: Origin,
}

fn inside<'a, 't>(node: Node<'_>, uses: &'a [Usage<'t>]) -> &'a [Usage<'t>] {
    let from = uses.partition_point(|u| u.object.start_byte() < node.start_byte());
    let to = uses.partition_point(|u| u.object.start_byte() < node.end_byte());
    &uses[from..to]
}

// A block in the callback body is not a boundary. Walk as far as
// the local's declaring block to distinguish capture from fresh creation.
fn deferred(mut node: Node<'_>, scope: Node<'_>) -> bool {
    for _ in 0..128 {
        if node == scope {
            return false;
        }
        if matches!(
            node.kind(),
            "lambda_expression" | "class_body" | "method_reference"
        ) {
            return true;
        }
        let Some(parent) = node.parent() else {
            break;
        };
        node = parent;
    }
    true
}

impl Pass<'_, '_, '_> {
    fn visit(
        &mut self,
        node: Node<'_>,
        uses: &[Usage<'_>],
        mut state: State,
        depth: u32,
    ) -> Result<State> {
        let uses = inside(node, uses);
        if matches!(state, State::Escaped | State::Terminated) {
            return Ok(state);
        }
        if depth > 64 || node.has_error() {
            return Ok(State::Escaped);
        }
        if uses.is_empty()
            && !matches!(
                node.kind(),
                "return_statement" | "throw_statement" | "block"
            )
        {
            return Ok(state);
        }
        match node.kind() {
            "block" | "constructor_body" => {
                for (i, stmt) in children(node).enumerate() {
                    if i >= 2048 {
                        return Ok(State::Escaped);
                    }
                    if i.is_multiple_of(128) {
                        self.report.budget.check()?;
                    }
                    state = self.visit(stmt, uses, state, depth + 1)?;
                    if matches!(state, State::Terminated | State::Escaped) {
                        break;
                    }
                }
            }
            "if_statement" => {
                if let Some(condition) = node.child_by_field_name("condition") {
                    state = self.expression(inside(condition, uses), state)?;
                }
                let mut branch = |field| -> Result<State> {
                    match node.child_by_field_name(field) {
                        Some(stmt) => self.visit(stmt, uses, state, depth + 1),
                        None => Ok(state),
                    }
                };
                state = branch("consequence")?.join(branch("alternative")?);
            }
            "while_statement" | "do_statement" | "for_statement" | "enhanced_for_statement" => {
                if let Some(value) = node.child_by_field_name("value") {
                    state = self.expression(inside(value, uses), state)?;
                }
                // An update on a previous iteration may reach the very first
                // read in this one. Compute an upper bound before reporting.
                for &usage in uses {
                    match effect(usage, self.text) {
                        Effect::Escape => return Ok(State::Escaped),
                        Effect::Populate => state = State::Unknown,
                        _ => {}
                    }
                }
                if let Some(body) = node.child_by_field_name("body") {
                    state = state.join(self.visit(body, uses, state, depth + 1)?);
                }
            }
            "return_statement" | "throw_statement" => {
                self.expression(uses, state)?;
                state = State::Terminated;
            }
            "local_variable_declaration" | "expression_statement" => {
                state = self.expression(uses, state)?
            }
            _ => return Ok(State::Escaped),
        }
        Ok(state)
    }

    fn expression(&mut self, uses: &[Usage<'_>], mut state: State) -> Result<State> {
        // Arguments run before the enclosing call. Source order alone can
        // mark remove(list.add(...)) as operating on an empty list.
        let mut order = uses.to_vec();
        order.sort_by_key(|u| u.call().unwrap_or(u.object).end_byte());
        for usage in order {
            if deferred(usage.object, self.scope) {
                return Ok(State::Escaped);
            }
            if state == State::Empty {
                facts::empty(self.report, self.text, self.origin, usage)?;
            }
            match effect(usage, self.text) {
                Effect::Clear => state = State::Empty,
                Effect::Populate => state = State::Unknown,
                Effect::Escape => return Ok(State::Escaped),
                Effect::Preserve => {}
            }
        }
        Ok(state)
    }
}
