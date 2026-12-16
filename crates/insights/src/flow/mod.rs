//! A demand-driven value graph, built from project source only. A call-site
//! stack prevents a path that enters a callee from leaving through another call.
mod extract;
mod graph;
mod trace;

use anyhow::{Context, Result, ensure};
use graph::{Graph, Key};
use rivo_core::{Budget, Project, slash};
use rivo_framework::spring::Spring;
use rivo_java::{Definition, RefId, Resolver, Snapshot};
use rivo_syntax::UseKind;
use serde_json::Value;
use std::collections::BTreeSet;

pub enum Origin<'a> {
    Symbol(&'a str, Option<&'a str>),
    Position(&'a str, usize, usize),
}
pub struct Limits {
    pub depth: usize,
    pub nodes: usize,
    pub files: usize,
    pub forward: bool,
}

struct Analysis<'a> {
    project: &'a Project,
    resolver: Resolver<'a>,
    spring: &'a Spring,
    budget: &'a Budget,
    limits: Limits,
    graph: Graph,
    inspected: BTreeSet<u32>,
    scanned_setters: BTreeSet<u32>,
    setters: BTreeSet<rivo_java::SymbolId>,
    loaded: BTreeSet<u32>,
    expanded: BTreeSet<Definition>,
    bytes: u64,
}

pub fn trace(
    p: &Project,
    db: &Snapshot,
    spring: &Spring,
    origin: Origin<'_>,
    limits: Limits,
    budget: &Budget,
) -> Result<Value> {
    ensure!(
        (1..=256).contains(&limits.files)
            && (1..=2000).contains(&limits.nodes)
            && limits.depth <= 64,
        "Invalid data-flow depth, maxNodes or maxFiles"
    );
    let mut flow = Analysis {
        project: p,
        resolver: Resolver::new(db),
        spring,
        budget,
        limits,
        graph: Graph::default(),
        loaded: BTreeSet::new(),
        inspected: BTreeSet::new(),
        scanned_setters: BTreeSet::new(),
        setters: BTreeSet::new(),
        expanded: BTreeSet::new(),
        bytes: 0,
    };
    let start = match origin {
        Origin::Symbol(query, param) => {
            let id = db.lookup(query)?;
            let parameter = param
                .map(|param| {
                    db.symbol(id)
                        .params
                        .iter()
                        .position(|p| p.name == param)
                        .map(|i| i as u32)
                        .context("Unknown parameter")
                })
                .transpose()?;
            ensure!(
                !db.symbol(id).kind.is_type(),
                "Choose a method, a parameter or a value"
            );
            Key::Value(Definition {
                symbol: id,
                parameter,
            })
        }
        Origin::Position(path, line, column) => {
            ensure!(line > 0 && column > 0, "Coordinates are one-based");
            let path = slash(&p.resolve_uri(path)?);
            let file = db.file(&path)?;
            flow.load(file)?;
            let reference = db.unit(file).refs.iter().enumerate().find(|(_, r)| {
                r.at.line as usize == line
                    && (r.at.column as usize..r.at.column as usize + r.name.encode_utf16().count())
                        .contains(&column)
            });
            if let Some((n, r)) = reference
                && matches!(r.kind, UseKind::Call | UseKind::New)
            {
                let id = RefId {
                    file,
                    local: n as u32,
                };
                Key::Call(id)
            } else if let Some((n, _)) = reference
                && let Some(&key) = flow.graph.reads.get(&RefId {
                    file,
                    local: n as u32,
                })
            {
                key
            } else {
                let d = flow.resolver.at(&path, line, column)?;
                ensure!(
                    !db.symbol(d.symbol).kind.is_type(),
                    "Choose a method, a parameter or a value"
                );
                Key::Value(d)
            }
        }
    };
    flow.walk(start)
}
