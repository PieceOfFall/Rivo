//! Introduce one explicitly typed Java local. The selected expression and all
//! surrounding source tokens stay intact, including comments and line endings.
mod order;
mod verify;

pub use crate::selection::Request;
use crate::{Plan, Stop, review, target};
use anyhow::Result;
use rivo_core::{Budget, Change, Project};
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::{Expr, Kind, Lang, UseKind};
use serde_json::json;
use std::collections::BTreeMap;
use tree_sitter::Node;

fn invalid() -> Stop {
    Stop::new(
        "invalid_selection",
        "Select exactly one expression inside a Java method body.",
    )
}

struct Selection<'s, 't> {
    db: &'s Snapshot,
    budget: &'s Budget,
    text: &'s str,
    name: &'s str,
    method: SymbolId,
    expr: Node<'t>,
}

impl<'s, 't> Selection<'s, 't> {
    fn new(
        db: &'s Snapshot,
        budget: &'s Budget,
        req: &'s Request,
        file: u32,
        text: &'s str,
        root: Node<'t>,
    ) -> Result<Self> {
        let range = req.range(text, invalid)?;
        let expr = root
            .named_descendant_for_byte_range(range.start, range.end)
            .filter(|n| n.byte_range() == range && !n.is_extra())
            .ok_or_else(invalid)?;
        if !matches!(
            expr.kind(),
            "identifier"
                | "this"
                | "field_access"
                | "array_access"
                | "method_invocation"
                | "array_creation_expression"
                | "object_creation_expression"
                | "binary_expression"
                | "parenthesized_expression"
                | "cast_expression"
                | "unary_expression"
                | "instanceof_expression"
                | "decimal_integer_literal"
                | "hex_integer_literal"
                | "binary_integer_literal"
                | "octal_integer_literal"
                | "decimal_floating_point_literal"
                | "hex_floating_point_literal"
                | "character_literal"
                | "string_literal"
                | "true"
                | "false"
                | "null_literal"
                | "ternary_expression"
        ) {
            return Err(invalid().into());
        }
        let mut enclosing = expr;
        let mut method = None;
        for _ in 0..192 {
            enclosing = enclosing.parent().ok_or_else(invalid)?;
            match enclosing.kind() {
                "method_declaration" => {
                    let body = enclosing.child_by_field_name("body").ok_or_else(invalid)?;
                    if !body.byte_range().contains(&expr.start_byte()) {
                        return Err(invalid().into());
                    }
                    let at = enclosing
                        .child_by_field_name("name")
                        .ok_or_else(invalid)?
                        .start_byte() as u32;
                    let local = db
                        .unit(file)
                        .symbols
                        .iter()
                        .position(|s| s.at.start == at && s.kind == Kind::Method)
                        .ok_or_else(invalid)?;
                    method = Some(SymbolId {
                        file,
                        local: local as u32,
                    });
                    break;
                }
                "lambda_expression" | "constructor_body" | "class_body" | "annotation"
                | "marker_annotation" => return Err(invalid().into()),
                _ => {}
            }
        }
        let method = method.ok_or_else(invalid)?;
        let name = req.new_name.as_str();
        if !target::valid(name, Lang::Java) {
            return Err(
                Stop::new("invalid_name", "Choose a valid Java local variable name.").into(),
            );
        }
        let unit = db.unit(file);
        let class = db.owner_type(method);
        let scope = db.symbol(method);
        if scope.params.iter().any(|p| p.name == name)
            || scope.type_params.iter().any(|p| p == name)
            || unit.symbols.iter().any(|s| {
                s.name == name
                    && !s.kind.callable()
                    && (scope.extent.contains(&s.at.start)
                        || s.owner == class.map(|id| id.local)
                        || s.kind.is_type())
            })
            || unit.refs.iter().any(|r| {
                r.name == name
                    && scope.extent.contains(&r.at.start)
                    && matches!(r.kind, UseKind::Value | UseKind::Type)
                    && r.receiver == Expr::Unqualified
            })
        {
            return Err(Stop::new(
                "name_conflict",
                "Choose a name unused by the enclosing method and class.",
            )
            .into());
        }
        Ok(Self {
            db,
            budget,
            text,
            name,
            method,
            expr,
        })
    }
}

pub fn plan(project: &Project, db: &Snapshot, request: &Request, budget: &Budget) -> Result<Plan> {
    budget.check()?;
    review::reviewed(prepare(project, db, request, budget))
}

fn prepare(project: &Project, db: &Snapshot, request: &Request, budget: &Budget) -> Result<Plan> {
    let (file, text, tree) = request.source(project, db, budget)?;
    let selection = Selection::new(db, budget, request, file, &text, tree.root_node())?;
    let mut resolver = Resolver::new(db);
    let anchor = selection.anchor(&mut resolver)?;
    let (canonical,ty) = resolver
        .standalone_type(selection.method, &text, selection.expr)
        .ok_or_else(|| Stop::new(
            "unknown_type",
            "A standalone Java type could not be established. Select a typed expression or add an explicit cast.",
        ))?;
    let edit = selection.render(anchor, &ty);
    let overlay = db.overlay([(file, edit.text.as_str())], budget)?;
    selection.verify(&mut resolver, &overlay, &edit, &canonical)?;
    let mut hash = review::fingerprint(
        "rivo.java.extract_variable.v1",
        project,
        request,
        db,
        budget,
    )?;
    hash.update(&overlay.unit(file).hash);
    let result = json!({"ok":true,"applied":false,"planId":hash.finalize().to_hex().to_string(),
        "resolvedSymbol":db.signature(selection.method),
        "variable":{"name":selection.name,"type":ty},
        "affects":{"files":1,"declarations":1,"usages":1}});
    Ok(Plan {
        result,
        changes: vec![Change {
            path: db.path(file).into(),
            before: Some(text),
            after: Some(edit.text),
        }],
        moved: BTreeMap::new(),
    })
}
