//! Conditions on stable operands across adjacent guards and nested branches.
//! Resolve each variable before comparing. Reading a mutable field, assigning
//! a value, or invoking an unknown method stops the proof.
use super::{DUPLICATE, unparen, warn};
use crate::{
    Collector,
    flow::{children, condition},
};
use anyhow::Result;
use rivo_java::{Definition, Resolver};
use rivo_syntax::Kind;
use tree_sitter::Node;

#[derive(Eq, PartialEq, Ord, PartialOrd)]
enum Term<'s> {
    Local(Definition),
    Read(Definition, Option<Definition>),
    Literal(&'s str),
    Length(Box<Self>),
    Cell(Box<Self>, Box<Self>),
    StringCall(&'s str, Box<Self>, Option<Box<Self>>),
}

struct Context<'a, 'db, 's> {
    r: &'a mut Resolver<'db>,
    file: u32,
    text: &'s str,
}

impl<'s> Context<'_, '_, 's> {
    fn term(&mut self, node: Node<'_>, depth: usize) -> Option<Term<'s>> {
        if depth > 5 {
            return None;
        }
        let node = unparen(node);
        let raw = &self.text[node.byte_range()];
        let next = depth + 1;
        match node.kind() {
            "identifier" => {
                let site = self
                    .r
                    .db
                    .reference_at(self.file, node.start_byte() as u32)?;
                let def = self.r.definition(site)?;
                (def.parameter.is_some() || self.r.db.symbol(def.symbol).kind == Kind::Local)
                    .then_some(Term::Local(def))
            }
            "null_literal"
            | "true"
            | "false"
            | "decimal_integer_literal"
            | "character_literal"
            | "string_literal" => Some(Term::Literal(raw)),
            "array_access" => Some(Term::Cell(
                Box::new(self.term(node.child_by_field_name("array")?, next)?),
                Box::new(self.term(node.child_by_field_name("index")?, next)?),
            )),
            "field_access" => {
                let field = node.child_by_field_name("field")?;
                if &self.text[field.byte_range()] != "length" {
                    return None;
                }
                let site = self
                    .r
                    .db
                    .reference_at(self.file, field.start_byte() as u32)?;
                if !self.r.receiver_type(site)?.ends_with("[]") {
                    return None;
                }
                Some(Term::Length(Box::new(
                    self.term(node.child_by_field_name("object")?, next)?,
                )))
            }
            "method_invocation" => {
                let name = node.child_by_field_name("name")?;
                let method = &self.text[name.byte_range()];
                let site = self
                    .r
                    .db
                    .reference_at(self.file, name.start_byte() as u32)?;
                if self.r.db.reference(site).args.is_empty()
                    && !self.r.db.named(method).is_empty()
                    && let Some(def) = self.r.definition(site)
                    && crate::calls::read_kind(self.r.db, def.symbol).is_some()
                {
                    let receiver = match node.child_by_field_name("object").map(unparen) {
                        None => None,
                        Some(n) if n.kind() == "this" => None,
                        Some(n) => {
                            let Term::Local(value) = self.term(n, next)? else {
                                return None;
                            };
                            Some(value)
                        }
                    };
                    return Some(Term::Read(def, receiver));
                }
                if !matches!(
                    method,
                    "length" | "isEmpty" | "endsWith" | "startsWith" | "trim"
                ) {
                    return None;
                }
                if self.r.api_method(site, None)?.owner != "java.lang.String" {
                    return None;
                }
                let object = self.term(node.child_by_field_name("object")?, next)?;
                let mut args = children(node.child_by_field_name("arguments")?);
                let argument = match args.next() {
                    None => None,
                    Some(n) => Some(Box::new(self.term(n, next)?)),
                };
                if args.next().is_some() {
                    return None;
                }
                Some(Term::StringCall(method, Box::new(object), argument))
            }
            _ => None,
        }
    }

    fn predicate<'t>(&mut self, node: Node<'t>) -> Option<Predicate<'s, 't>> {
        let expr = unparen(condition(node)?);
        if expr.byte_range().len() > 1024 {
            return None;
        }
        let mut core = expr;
        let mut inverted = false;
        if expr.kind() == "unary_expression" && expr.child_by_field_name("operator")?.kind() == "!"
        {
            inverted = true;
            core = unparen(expr.child_by_field_name("operand")?);
        }
        let key = if core.kind() == "binary_expression" {
            let mut l = self.term(core.child_by_field_name("left")?, 0)?;
            let mut r = self.term(core.child_by_field_name("right")?, 0)?;
            let op = match core.child_by_field_name("operator")?.kind() {
                "==" => "==",
                "!=" => {
                    inverted = !inverted;
                    "=="
                }
                ">" => {
                    std::mem::swap(&mut l, &mut r);
                    "<"
                }
                ">=" => {
                    std::mem::swap(&mut l, &mut r);
                    "<="
                }
                "<" => "<",
                "<=" => "<=",
                _ => return None,
            };
            if op == "==" && l > r {
                std::mem::swap(&mut l, &mut r);
            }
            (l, op, Some(r))
        } else {
            (self.term(core, 0)?, "", None)
        };
        Some(Predicate {
            expr,
            core,
            key,
            inverted,
        })
    }
}

struct Predicate<'s, 't> {
    expr: Node<'t>,
    core: Node<'t>,
    key: (Term<'s>, &'static str, Option<Term<'s>>),
    inverted: bool,
}

fn leaves(mut statement: Node<'_>) -> bool {
    if statement.kind() == "block" {
        let Some(last) = children(statement).last() else {
            return false;
        };
        statement = last;
    }
    matches!(
        statement.kind(),
        "return_statement" | "throw_statement" | "break_statement" | "continue_statement"
    )
}

impl Term<'_> {
    // Calls cannot change a local reference or the length of that same
    // array. An indexed value can change and uses the flow engine's own facts.
    fn stable(&self) -> bool {
        match self {
            Self::Cell(..) | Self::Read(..) => false,
            Self::Length(value) => value.stable(),
            Self::StringCall(_, receiver, arg) => {
                receiver.stable() && arg.as_deref().is_none_or(Self::stable)
            }
            _ => true,
        }
    }
}

fn invocation(stmt: Node<'_>) -> bool {
    let Some(call) = children(stmt)
        .next()
        .filter(|n| n.kind() == "method_invocation")
    else {
        return false;
    };
    let mut cursor = call.walk();
    for _ in 0..64 {
        if matches!(
            cursor.node().kind(),
            "assignment_expression" | "update_expression"
        ) {
            return false;
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return true;
            }
        }
    }
    false
}

fn earlier(mut node: Node<'_>) -> Option<(Node<'_>, bool, bool)> {
    let parent = node.parent()?;
    let mut adjacent = true;
    if parent.kind() == "block" {
        let mut prev = node.prev_named_sibling();
        for _ in 0..32 {
            let Some(p) = prev else { break };
            match p.kind() {
                "line_comment" | "block_comment" => {}
                "expression_statement" if invocation(p) => adjacent = false,
                "if_statement"
                    if p.child_by_field_name("alternative").is_none()
                        && leaves(p.child_by_field_name("consequence")?) =>
                {
                    return Some((p, false, adjacent));
                }
                _ => return None,
            }
            prev = p.prev_named_sibling();
        }
        if prev.is_some() {
            return None;
        }
        node = parent;
    }
    let outer = node.parent().filter(|n| n.kind() == "if_statement")?;
    Some((
        outer,
        outer.child_by_field_name("consequence") == Some(node),
        adjacent,
    ))
}

pub(super) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    mut node: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(mut previous) = earlier(node) else {
        return Ok(());
    };
    let mut cx = Context { r, file, text };
    let Some(current) = cx.predicate(node) else {
        return Ok(());
    };
    let mut adjacent = true;
    for _ in 0..16 {
        let (prior, outcome, direct) = previous;
        adjacent &= direct;
        let Some(other) = cx.predicate(prior) else {
            break;
        };
        if other.key == current.key {
            let same = other.inverted == current.inverted;
            if adjacent && same {
                for target in [other.core, current.core] {
                    let raw = &text[target.byte_range()];
                    warn(
                        report,
                        target,
                        text,
                        target.start_byte(),
                        DUPLICATE,
                        format!("Duplicate condition '{raw}'"),
                    )?;
                }
            }
            if !current.key.0.stable() || current.key.2.as_ref().is_some_and(|t| !t.stable()) {
                break;
            }
            let result = outcome == same;
            let expr = current.expr;
            let at = report.lines.position(expr.start_byte())?;
            if !report.problems.iter().any(|p| {
                p.line == at.line
                    && p.column == at.column
                    && p.inspection_id.as_deref() == Some("ConstantValue")
            }) {
                let raw = &text[expr.byte_range()];
                warn(
                    report,
                    expr,
                    text,
                    expr.start_byte(),
                    "ConstantValue",
                    format!("Condition '{raw}' is always '{result}'"),
                )?;
            }
            break;
        }
        node = prior;
        let Some(next) = earlier(node) else { break };
        previous = next;
    }
    Ok(())
}

pub(super) fn equivalent(
    r: &mut Resolver<'_>,
    file: u32,
    text: &str,
    left: Node<'_>,
    right: Node<'_>,
) -> bool {
    let mut cx = Context { r, file, text };
    if left.byte_range().len() > 1024 || right.byte_range().len() > 1024 {
        return false;
    }
    cx.term(left, 0)
        .is_some_and(|a| cx.term(right, 0).as_ref() == Some(&a))
}
