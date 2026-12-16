//! Move consecutive Java statements into a private method of the same class.
//! Only the proposed overlay is reparsed. Applying always recreates the plan.
mod flow;
mod render;
mod selection;
mod verify;

pub use crate::selection::Request;
use crate::{Plan, review};
use anyhow::Result;
use rivo_core::{Budget, Change, Project};
use rivo_java::{Resolver, Snapshot, SymbolId};
use serde_json::json;
use std::{collections::BTreeMap, ops::Range};
use tree_sitter::Node;

struct Selection<'a, 't> {
    source: &'a str,
    db: &'a Snapshot,
    budget: &'a Budget,
    name: &'a str,
    method: SymbolId,
    node: Node<'t>,
    range: Range<usize>,
    terminal: bool,
}

pub fn plan(project: &Project, db: &Snapshot, request: &Request, budget: &Budget) -> Result<Plan> {
    budget.check()?;
    review::reviewed(prepare(project, db, request, budget))
}

fn prepare(project: &Project, db: &Snapshot, request: &Request, budget: &Budget) -> Result<Plan> {
    let (file, source, tree) = request.source(project, db, budget)?;
    let selection = Selection::new(db, file, request, &source, tree.root_node(), budget)?;
    let mut resolver = Resolver::new(db);
    let flow = selection.flow(&mut resolver)?;
    let edit = selection.render(&flow)?;
    let overlay = db.overlay([(file, edit.text.as_str())], budget)?;
    let helper = selection.verify(&mut resolver, &overlay, &edit, &flow)?;
    let mut hash =
        review::fingerprint("rivo.java.extract_method.v1", project, request, db, budget)?;
    hash.update(&file.to_le_bytes());
    hash.update(&overlay.unit(file).hash);
    let result = json!({"ok":true,"applied":false,"planId":hash.finalize().to_hex().to_string(),
        "resolvedSymbol":db.signature(selection.method),"newSignature":overlay.signature(helper),
        "parameters":flow.inputs,"output":flow.output,
        "affects":{"files":1,"declarations":1,"usages":1}});
    Ok(Plan {
        result,
        changes: vec![Change {
            path: db.path(file).into(),
            before: Some(source),
            after: Some(edit.text),
        }],
        moved: BTreeMap::new(),
    })
}
