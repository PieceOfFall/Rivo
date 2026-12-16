//! Reverse dependencies and source-linked test selection.
mod graph;
mod input;

use anyhow::{Result, ensure};
pub use input::{Source, pending};
use rivo_core::{Budget, Project};
use rivo_framework::spring::Spring;
use rivo_java::Snapshot;
use rivo_project::ProjectModel;
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::Path};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Test {
    pub class_name: String,
    pub method: String,
    pub file_path: String,
    pub symbol: String,
    pub module: Option<String>,
    pub line: u32,
    pub path: Vec<String>,
}

pub struct Impact {
    pub roots: Vec<Value>,
    pub affected: Vec<Value>,
    pub endpoints: Vec<Value>,
    pub tests: Vec<Test>,
    pub files: BTreeSet<String>,
    pub modules: BTreeSet<String>,
    pub warnings: Vec<String>,
    pub ambiguous: usize,
    pub truncated: bool,
}

pub struct Limits {
    pub depth: usize,
    pub nodes: usize,
}

impl Impact {
    pub fn analyze(
        p: &Project,
        db: &Snapshot,
        spring: &Spring,
        source: Source,
        limits: Limits,
        budget: &Budget,
    ) -> Result<Self> {
        ensure!(
            limits.depth <= 32 && (1..=5000).contains(&limits.nodes),
            "Invalid depth or maxNodes"
        );
        let seeds = input::Seeds::collect(source, p, db, budget)?;
        let graph = graph::Graph::build(&seeds, db, spring, limits.depth, limits.nodes, budget)?;
        let model = ProjectModel::discover(p, budget)?;
        let mut roots = Vec::new();
        let mut affected = Vec::new();
        let mut tests = Vec::new();
        let mut modules = BTreeSet::new();
        for (pos, node) in graph.nodes.iter().enumerate() {
            budget.check()?;
            let id = node.id;
            let sym = db.symbol(id);
            let file = db.path(id.file);
            let module = model.module_for(Path::new(file)).map(|m| m.name.clone());
            if let Some(m) = &module {
                modules.insert(m.clone());
            }
            let mut row = db.describe(id);
            row["module"] = json!(module);
            if let Some(parent) = node.parent {
                row["reason"] = json!(node.reason);
                row["via"] = json!(db.signature(graph.nodes[parent].id));
                row["distance"] = json!(node.depth);
                if let Some(site) = node.site {
                    row["reference"] = db.reference_position(site);
                }
                affected.push(row);
            } else {
                roots.push(row);
            }
            if rivo_run::is_test(sym)
                && let Some(owner) = db.owner_type(id)
            {
                tests.push(Test {
                    class_name: db.binary_name(owner),
                    method: sym.name.clone(),
                    file_path: file.to_owned(),
                    symbol: db.signature(id),
                    line: sym.at.line,
                    module,
                    path: graph.path(db, pos),
                });
            }
        }
        let endpoints = spring
            .routes
            .iter()
            .filter(|r| graph.seen.contains_key(&r.handler) || graph.seen.contains_key(&r.binding))
            .map(|r| json!({"method":r.method,"path":r.path,"handler":db.describe(r.handler)}))
            .collect();
        Ok(Self {
            roots,
            affected,
            endpoints,
            tests,
            files: seeds.files,
            modules,
            warnings: seeds.warnings,
            ambiguous: graph.ambiguous,
            truncated: graph.truncated,
        })
    }

    pub fn report(&self, only_tests: bool, offset: usize, limit: usize) -> Result<Value> {
        ensure!((1..=500).contains(&limit), "limit must be in 1..=500");
        let total = if only_tests {
            self.tests.len()
        } else {
            self.affected.len()
        };
        let skip = if only_tests { offset } else { 0 };
        let mut output = json!({"changedFiles":self.files,"total":total,"truncated":self.truncated,
            "ambiguousReferences":self.ambiguous,"warnings":self.warnings,
            "tests":self.tests.iter().skip(skip).take(limit).collect::<Vec<_>>(),
            "testCount":self.tests.len()});
        if !only_tests {
            output["modules"] = json!(self.modules);
            output["affected"] = json!(
                self.affected
                    .iter()
                    .skip(offset)
                    .take(limit)
                    .collect::<Vec<_>>()
            );
            output["roots"] = json!(self.roots.iter().take(limit).collect::<Vec<_>>());
            output["rootCount"] = json!(self.roots.len());
            output["endpoints"] = json!(self.endpoints.iter().take(limit).collect::<Vec<_>>());
            output["endpointCount"] = json!(self.endpoints.len());
        }
        let next = offset.saturating_add(limit);
        if next < total {
            output["nextOffset"] = json!(next);
        }
        ensure!(
            serde_json::to_vec(&output)?.len() <= 4 * 1024 * 1024,
            "Reduce the impact page size"
        );
        Ok(output)
    }
}

pub(crate) fn endpoints(
    db: &Snapshot,
    spring: &Spring,
    id: rivo_java::SymbolId,
    budget: &Budget,
) -> Result<(Vec<Value>, bool)> {
    let mut seeds = input::Seeds::default();
    seeds.symbols.insert(id);
    let graph = graph::Graph::build(&seeds, db, spring, 8, 1000, budget)?;
    let mut routes = spring
        .routes
        .iter()
        .filter(|r| graph.seen.contains_key(&r.handler) || graph.seen.contains_key(&r.binding));
    let endpoints = routes
        .by_ref()
        .take(100)
        .map(|r| json!({"method":r.method,"path":r.path,"handler":db.describe(r.handler)}))
        .collect();
    Ok((endpoints, graph.truncated || routes.next().is_some()))
}
