//! Source-only Java change signature. Plans are recomputed on apply, including
//! caller lookup, source hashes and post-edit binding checks.
mod implicit;
mod javadoc;
mod kotlin;
mod lists;
mod parameters;
mod render;
mod sites;
mod verify;

use crate::{Plan, Stop};
use anyhow::Result;
use parameters::Layout;
pub use parameters::Parameter;
use rivo_core::{Budget, Change, Project};
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::Kind;
use serde::Deserialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub symbol_fqn: String,
    pub parameters: Vec<Parameter>,
}

struct Analysis<'a> {
    resolver: Resolver<'a>,
    budget: &'a Budget,
    layout: Layout,
    family: BTreeSet<SymbolId>,
}

pub fn plan(project: &Project, db: &Snapshot, request: &Request, budget: &Budget) -> Result<Plan> {
    budget.check()?;
    crate::review::reviewed(prepare(project, db, request, budget))
}

fn prepare(project: &Project, db: &Snapshot, request: &Request, budget: &Budget) -> Result<Plan> {
    let target = db
        .lookup(&request.symbol_fqn)
        .map_err(|e| Stop::new("invalid_target", e.to_string()))?;
    let symbol = db.symbol(target);
    if symbol.kind != Kind::Method {
        return Err(Stop::new("invalid_target", "Select a Java method.").into());
    }
    let layout = Layout::new(symbol.params.len(), &request.parameters)?;
    let resolver = Resolver::new(db);
    let family = resolver
        .method_family(target, budget)?
        .into_iter()
        .collect();
    let mut analysis = Analysis {
        resolver,
        layout,
        budget,
        family,
    };
    let sites = analysis.collect(project, &symbol.name)?;
    let mut edits = BTreeMap::new();
    let mut size = 0;
    for (&file, lists) in &sites {
        budget.check()?;
        let text = db.files[file as usize].checked_text(project)?;
        let edit = analysis.rewrite(file, text, lists)?;
        size += edit.before.len() + edit.after.len();
        if size > 128 * 1024 * 1024 {
            return Err(Stop::new("edit_limit", "The combined edits exceed 128 MiB.").into());
        }
        edits.insert(file, edit);
    }
    let overlay = db.overlay(
        edits.iter().map(|(&file, e)| (file, e.after.as_str())),
        budget,
    )?;
    analysis.verify(&overlay, &edits, &symbol.name)?;
    let mut hash = crate::review::fingerprint(
        "rivo.java.change_signature.v2",
        project,
        request,
        db,
        budget,
    )?;
    let mut changes = Vec::new();
    for (file, edit) in edits {
        hash.update(&file.to_le_bytes());
        hash.update(&overlay.unit(file).hash);
        changes.push(Change {
            path: db.path(file).into(),
            before: Some(edit.before),
            after: Some(edit.after),
        });
    }
    let declarations = analysis.family.len();
    let usages = sites.values().map(Vec::len).sum::<usize>() - declarations;
    let result = json!({"ok":true,"applied":false,"planId":hash.finalize().to_hex().to_string(),
        "resolvedSymbol":db.signature(target),"newSignature":overlay.signature(target),
        "affects":{"files":changes.len(),"declarations":declarations,"usages":usages}});
    Ok(Plan {
        result,
        changes,
        moved: BTreeMap::new(),
    })
}
