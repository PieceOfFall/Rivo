//! Backward local-value lookup for JavaSourceInference.
//!
//! A read depends on the state *before its containing statement*. In particular
//! the RHS of an assignment can depend on the old value of its LHS. Evaluating
//! these dependencies with an explicit stack keeps long chains off the MCP
//! worker stack. Cache by statement and declaration, so both arms of a ternary
//! can read the old value without expanding the preceding chain twice.
use super::Inference;
use super::{
    Doc, Nullability, first_non_comment_child, skip_parens_and_casts, stmt_requires_nonnull,
};
use crate::SymbolId;
use anyhow::Result;
use std::collections::HashMap;
use tree_sitter::{Node, Tree};

use Returned::{Delegate, NotNull, Nullable, Unknown};

/// A proved non-null delegate keeps its *name* until every reachable
/// return has been merged. Two different delegate names force Unknown,
/// even if a contract can still prove each individual call non-null.
#[derive(Clone, Copy)]
enum Returned<'t> {
    Top,
    Unknown,
    Nullable,
    NotNull,
    Delegate(&'t str),
}

impl Returned<'_> {
    fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::Top, value) | (value, Self::Top) => value,
            (Nullable, _) | (_, Nullable) => Nullable,
            (Unknown, _) | (_, Unknown) => Unknown,
            (NotNull, value) | (value, NotNull) => value,
            (Delegate(a), Delegate(b)) if a == b => self,
            (Delegate(_), Delegate(_)) => Unknown,
        }
    }
}

#[derive(Clone, Copy)]
struct Local<'t> {
    name: &'t str,
    declaration: usize,
}

// None means "no evidence here, keep looking". Some(Unknown) is a barrier
// such as a write inside a loop. Looking past that barrier would be unsound.
type Evidence<'t> = Option<Returned<'t>>;

enum Task<'t> {
    Value(Evidence<'t>),
    Expression(Node<'t>),
    Before(Node<'t>, Local<'t>),
    Remember(Node<'t>, Local<'t>),
    Statement(Node<'t>, Local<'t>),
    Previous(Node<'t>, Local<'t>, bool),
    NextArm(Node<'t>),
    Merge(Returned<'t>),
    Else(Node<'t>, Local<'t>),
    JoinIf(Node<'t>, Local<'t>, Evidence<'t>),
}

struct Flow<'a, 'db, 't> {
    doc: &'a Doc<'db>,
    id: SymbolId,
    text: &'t str,
    tree: &'t Tree,
    visited: &'a mut Inference,
    before: HashMap<(Node<'t>, usize), Returned<'t>>,
    work: Vec<Task<'t>>,
}

impl Doc<'_> {
    pub(super) fn infer_return_nullability<'t>(
        &self,
        id: SymbolId,
        text: &'t str,
        tree: &'t Tree,
        body: Node<'t>,
        visited: &mut Inference,
    ) -> Result<Nullability> {
        let mut flow = Flow {
            doc: self,
            id,
            text,
            tree,
            visited,
            before: HashMap::new(),
            work: Vec::new(),
        };
        let mut acc = Returned::Top;
        let mut exits = false;
        let mut stack = vec![body];
        let mut steps = 0;
        while let Some(node) = stack.pop() {
            steps += 1;
            if steps % 64 == 0 {
                self.budget.check()?;
            }
            match node.kind() {
                "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "lambda_expression"
                | "class_body" => continue,
                "return_statement" => {
                    let value = match first_non_comment_child(node) {
                        Some(expr) => flow.evaluate(expr)?,
                        None => Unknown,
                    };
                    acc = acc.merge(value);
                }
                "method_invocation"
                    if node
                        .child_by_field_name("name")
                        .is_some_and(|n| &text[n.byte_range()] == "exit")
                        && node.child_by_field_name("object").is_some_and(|n| {
                            n.kind() == "identifier" && &text[n.byte_range()] == "System"
                        }) =>
                {
                    exits = true
                }
                _ => {}
            }
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor));
        }
        Ok(match acc {
            Nullable if !exits => Nullability::Nullable,
            NotNull | Delegate(_) if !body.has_error() => Nullability::NotNull,
            _ => Nullability::Unknown,
        })
    }
}

impl<'t> Flow<'_, '_, 't> {
    fn evaluate(&mut self, expr: Node<'t>) -> Result<Returned<'t>> {
        use Task::*;
        self.work.push(Expression(expr));
        let mut result = None;
        let mut steps = 0;
        while let Some(task) = self.work.pop() {
            steps += 1;
            if steps % 64 == 0 {
                self.doc.budget.check()?;
            }
            match task {
                Value(value) => result = value,
                Expression(node) => self.expression(skip_parens_and_casts(node))?,
                Before(stmt, local) => {
                    if let Some(&value) = self.before.get(&(stmt, local.declaration)) {
                        result = Some(value);
                    } else {
                        self.work.push(Remember(stmt, local));
                        self.previous(stmt, local, true)?;
                    }
                }
                Remember(stmt, local) => {
                    // The light-tree visitor drops nullable evidence on local
                    // reads in parameterized methods, not on a direct null return.
                    let value = match result {
                        Some(Nullable) if !self.doc.db.symbol(self.id).params.is_empty() => Unknown,
                        value => value.unwrap_or(Unknown),
                    };
                    self.before.insert((stmt, local.declaration), value);
                    result = Some(value);
                }
                Statement(stmt, local) => self.statement(stmt, local)?,
                Previous(stmt, local, climb) => {
                    if result.is_none() {
                        self.previous(stmt, local, climb)?;
                    }
                }
                NextArm(right) => {
                    self.work.push(Merge(result.unwrap_or(Unknown)));
                    self.work.push(Expression(right));
                }
                Merge(left) => result = Some(left.merge(result.unwrap_or(Unknown))),
                Else(stmt, local) => {
                    self.work.push(JoinIf(stmt, local, result));
                    self.work.push(branch(stmt, "alternative", local));
                }
                JoinIf(stmt, local, left) => {
                    result = self.join_if(stmt, local, left, result)?;
                }
            }
        }
        Ok(result.unwrap_or(Unknown))
    }

    fn expression(&mut self, expr: Node<'t>) -> Result<()> {
        use Task::*;
        let task = match expr.kind() {
            "null_literal" => Value(Some(Nullable)),
            "object_creation_expression"
            | "array_creation_expression"
            | "lambda_expression"
            | "method_reference"
            | "string_literal"
            | "text_block"
            | "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "character_literal"
            | "true"
            | "false"
            | "binary_expression" => Value(Some(NotNull)),
            "identifier" => self.read(expr)?,
            "ternary_expression" => {
                match (
                    expr.child_by_field_name("consequence"),
                    expr.child_by_field_name("alternative"),
                ) {
                    (Some(a), Some(b)) => {
                        self.work.push(NextArm(b));
                        Expression(a)
                    }
                    _ => Value(Some(Unknown)),
                }
            }
            "method_invocation" => {
                let nonnull = self
                    .doc
                    .call_info(self.id, self.text, self.tree, expr, self.visited)?
                    .return_not_null;
                let method = expr.child_by_field_name("name");
                Value(Some(match method {
                    Some(name) if nonnull => Delegate(&self.text[name.byte_range()]),
                    _ => Unknown,
                }))
            }
            _ => Value(Some(Unknown)),
        };
        self.work.push(task);
        Ok(())
    }

    fn read(&self, mut expr: Node<'t>) -> Result<Task<'t>> {
        let name = &self.text[expr.byte_range()];
        let Some(d) = self
            .doc
            .db
            .local_definition(self.id, expr.start_byte() as u32, name)
        else {
            return Ok(Task::Value(Some(Unknown)));
        };
        let local = Local {
            name,
            declaration: self.doc.db.definition_span(d).start as usize,
        };
        while let Some(parent) = expr.parent() {
            match parent.kind() {
                "return_statement" | "expression_statement" | "yield_statement" => {
                    return Ok(Task::Before(parent, local));
                }
                "ternary_expression" => {
                    let negated = parent.child_by_field_name("alternative") == Some(expr);
                    if (negated || parent.child_by_field_name("consequence") == Some(expr))
                        && let Some(cond) = parent.child_by_field_name("condition")
                        && self.guards(cond, local, negated)?
                    {
                        return Ok(Task::Value(Some(NotNull)));
                    }
                }
                "parenthesized_expression" | "cast_expression" | "assignment_expression" => {}
                _ => break,
            }
            expr = parent;
        }
        Ok(Task::Value(Some(Unknown)))
    }

    fn previous(&mut self, stmt: Node<'t>, local: Local<'t>, climb: bool) -> Result<()> {
        use Task::*;
        let Some(parent) = stmt.parent() else {
            self.work.push(Value(Some(Unknown)));
            return Ok(());
        };
        let task = match parent.kind() {
            "block" | "constructor_body" => {
                if let Some(prev) = stmt.prev_named_sibling() {
                    self.work.push(Previous(prev, local, climb));
                    Statement(prev, local)
                } else if climb {
                    Before(parent, local)
                } else {
                    Value(None)
                }
            }
            "if_statement" | "while_statement" | "synchronized_statement" => {
                let condition = parent
                    .child_by_field_name("condition")
                    .or_else(|| first_non_comment_child(parent));
                let negated = parent.child_by_field_name("alternative") == Some(stmt);
                if let Some(cond) = condition
                    && parent.kind() != "synchronized_statement"
                    && self.guards(cond, local, negated)?
                {
                    Value(Some(NotNull))
                } else if parent.kind() == "while_statement" {
                    Value(Some(Unknown))
                } else if let Some(cond) = condition
                    && let Some(effect) = self.effect(cond, local)?
                {
                    effect
                } else {
                    Before(parent, local)
                }
            }
            _ => Value(Some(Unknown)),
        };
        self.work.push(task);
        Ok(())
    }

    fn statement(&mut self, stmt: Node<'t>, local: Local<'t>) -> Result<()> {
        use Task::*;
        let task = match stmt.kind() {
            "expression_statement" => match first_non_comment_child(stmt) {
                Some(expr) => self.effect(expr, local)?.unwrap_or(Value(None)),
                None => Value(None),
            },
            "local_variable_declaration" => {
                let mut result = Value(None);
                for index in (0..stmt.named_child_count()).rev() {
                    let Some(decl) = stmt
                        .named_child(index as u32)
                        .filter(|n| n.kind() == "variable_declarator")
                    else {
                        continue;
                    };
                    let init = decl.child_by_field_name("value");
                    if decl
                        .child_by_field_name("name")
                        .is_some_and(|n| n.start_byte() == local.declaration)
                    {
                        result = init.map_or(Value(Some(Unknown)), Expression);
                        break;
                    }
                    if let Some(init) = init
                        && let Some(effect) = self.effect(init, local)?
                    {
                        result = effect;
                        break;
                    }
                }
                result
            }
            "block" => {
                if let Some(last) = last_statement(stmt) {
                    self.work.push(Previous(last, local, false));
                    Statement(last, local)
                } else {
                    Value(None)
                }
            }
            "if_statement" => {
                self.work.push(Else(stmt, local));
                branch(stmt, "consequence", local)
            }
            _ => Value(self.effects(stmt, local)?.write.then_some(Unknown)),
        };
        self.work.push(task);
        Ok(())
    }

    fn join_if(
        &self,
        stmt: Node<'t>,
        local: Local<'t>,
        mut left: Evidence<'t>,
        mut right: Evidence<'t>,
    ) -> Result<Evidence<'t>> {
        let then_exits = abrupt(stmt.child_by_field_name("consequence"));
        let else_exits = abrupt(stmt.child_by_field_name("alternative"));
        if let Some(condition) = stmt.child_by_field_name("condition") {
            if then_exits && !else_exits {
                if right.is_none() && self.guards(condition, local, true)? {
                    right = Some(NotNull);
                }
                left = right;
            } else if else_exits && !then_exits {
                if left.is_none() && self.guards(condition, local, false)? {
                    left = Some(NotNull);
                }
                right = left;
            }
            if left.is_none() || right.is_none() {
                let effect = self.effects(condition, local)?;
                let default = effect.evidence();
                for (value, negated) in [(&mut left, false), (&mut right, true)] {
                    if value.is_none() {
                        *value = if !effect.write && self.null_check(condition, local, negated) {
                            Some(NotNull)
                        } else {
                            default
                        };
                    }
                }
            }
        }
        Ok(match (left, right) {
            (Some(a), Some(b)) => Some(a.merge(b)),
            _ => self.effects(stmt, local)?.write.then_some(Unknown),
        })
    }

    fn effect(&self, expr: Node<'t>, local: Local<'t>) -> Result<Option<Task<'t>>> {
        if expr.kind() == "assignment_expression"
            && self.refers(expr.child_by_field_name("left"), local)
        {
            return Ok(Some(if operator(expr) == Some("=") {
                expr.child_by_field_name("right")
                    .map_or(Task::Value(Some(Unknown)), Task::Expression)
            } else {
                Task::Value(Some(NotNull))
            }));
        }
        let mut effect = self.effects(expr, local)?;
        effect.dereference |= stmt_requires_nonnull(expr, local.name, self.text);
        Ok(effect.evidence().map(|v| Task::Value(Some(v))))
    }

    fn refers(&self, node: Option<Node<'t>>, local: Local<'t>) -> bool {
        node.is_some_and(|n| n.kind() == "identifier" && &self.text[n.byte_range()] == local.name)
    }

    // Writes in any arm invalidate the old value. Dereferences only count
    // when that operand must execute. Combine both walks without conflating them.
    fn effects(&self, expr: Node<'t>, local: Local<'t>) -> Result<Effects> {
        let mut stack = vec![(expr, true)];
        let mut dereference = false;
        let mut steps = 0;
        while let Some((node, required)) = stack.pop() {
            steps += 1;
            if steps % 64 == 0 {
                self.doc.budget.check()?;
            }
            let first_only = match node.kind() {
                "lambda_expression" | "type_parameters" | "class_body" => continue,
                "assignment_expression" if self.refers(node.child_by_field_name("left"), local) => {
                    return Ok(Effects {
                        write: true,
                        dereference,
                    });
                }
                "update_expression" | "unary_expression"
                    if self.refers(first_non_comment_child(node), local) =>
                {
                    return Ok(Effects {
                        write: true,
                        dereference,
                    });
                }
                "method_invocation" | "field_access" if required => {
                    dereference |= self.refers(node.child_by_field_name("object"), local);
                    false
                }
                "array_access" if required => {
                    dereference |= self.refers(node.child_by_field_name("array"), local);
                    false
                }
                "ternary_expression" | "switch_expression" => true,
                "binary_expression" => matches!(operator(node), Some("&&" | "||")),
                _ => false,
            };
            let first = first_only.then(|| first_non_comment_child(node)).flatten();
            let mut cursor = node.walk();
            stack.extend(
                node.named_children(&mut cursor)
                    .map(|child| (child, required && (!first_only || Some(child) == first))),
            );
        }
        Ok(Effects {
            write: false,
            dereference,
        })
    }

    fn guards(&self, condition: Node<'t>, local: Local<'t>, negated: bool) -> Result<bool> {
        Ok(!self.effects(condition, local)?.write && self.null_check(condition, local, negated))
    }

    fn null_check(&self, condition: Node<'t>, local: Local<'t>, negated: bool) -> bool {
        let mut stack = vec![(condition, negated)];
        while let Some((expr, negated)) = stack.pop() {
            let expr = skip_parens_and_casts(expr);
            match (expr.kind(), operator(expr)) {
                ("binary_expression", Some(op)) if op == if negated { "==" } else { "!=" } => {
                    if self.refers(expr.child_by_field_name("left"), local)
                        && expr
                            .child_by_field_name("right")
                            .is_some_and(|n| skip_parens_and_casts(n).kind() == "null_literal")
                    {
                        return true;
                    }
                }
                ("binary_expression", Some(op)) if op == if negated { "||" } else { "&&" } => {
                    for field in ["left", "right"] {
                        if let Some(operand) = expr.child_by_field_name(field) {
                            stack.push((operand, negated));
                        }
                    }
                }
                ("unary_expression", Some("!")) => {
                    if let Some(inner) = first_non_comment_child(expr) {
                        stack.push((inner, !negated));
                    }
                }
                ("instanceof_expression", _)
                    if !negated && self.refers(expr.child_by_field_name("left"), local) =>
                {
                    return true;
                }
                _ => {}
            }
        }
        false
    }
}

struct Effects {
    write: bool,
    dereference: bool,
}

impl Effects {
    fn evidence(&self) -> Evidence<'static> {
        if self.write {
            Some(Unknown)
        } else {
            self.dereference.then_some(NotNull)
        }
    }
}

fn operator(node: Node<'_>) -> Option<&'static str> {
    node.child_by_field_name("operator").map(|n| n.kind())
}

fn branch<'t>(stmt: Node<'t>, field: &str, local: Local<'t>) -> Task<'t> {
    stmt.child_by_field_name(field)
        .map_or(Task::Value(None), |n| Task::Statement(n, local))
}

fn last_statement(block: Node<'_>) -> Option<Node<'_>> {
    let mut node = block.named_child(block.named_child_count().checked_sub(1)? as u32)?;
    while node.is_extra() {
        node = node.prev_named_sibling()?;
    }
    Some(node)
}

fn abrupt(mut stmt: Option<Node<'_>>) -> bool {
    while let Some(node) = stmt {
        if node.kind() != "block" {
            return matches!(
                node.kind(),
                "return_statement" | "throw_statement" | "continue_statement" | "break_statement"
            );
        }
        stmt = last_statement(node);
    }
    false
}
