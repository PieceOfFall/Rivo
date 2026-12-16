//! Visit one breadth-first layer at a time. Keep a single shortest evidence
//! path per reached declaration. Cycles cannot cause unbounded expansion.
use super::input::Seeds;
use anyhow::Result;
use rivo_core::Budget;
use rivo_framework::spring::Spring;
use rivo_java::{RefId, Resolver, Snapshot, SymbolId};
use rivo_syntax::{Kind, UseKind};
use std::collections::{BTreeMap, VecDeque};

pub(super) struct Node {
    pub id: SymbolId,
    pub depth: usize,
    pub parent: Option<usize>,
    pub site: Option<RefId>,
    pub reason: &'static str,
}

#[derive(Default)]
pub(super) struct Graph {
    pub nodes: Vec<Node>,
    pub seen: BTreeMap<SymbolId, usize>,
    pub ambiguous: usize,
    pub truncated: bool,
}

fn owning_declaration(db: &Snapshot, reference: RefId) -> Option<SymbolId> {
    let u = db.unit(reference.file);
    let mut local = db.reference(reference).owner()?;
    while u.symbols[local as usize].kind == Kind::Local {
        local = u.symbols[local as usize].owner.filter(|n| *n < local)?;
    }
    Some(SymbolId {
        file: reference.file,
        local,
    })
}

impl Graph {
    pub fn build(
        seeds: &Seeds,
        db: &Snapshot,
        spring: &Spring,
        depth: usize,
        limit: usize,
        budget: &Budget,
    ) -> Result<Self> {
        let mut resolver = Resolver::new(db);
        let mut graph = Self::default();
        let mappings = rivo_framework::mapstruct::Mappings::collect(db, budget)?;
        let mut queue = VecDeque::new();
        for &id in &seeds.symbols {
            if graph.nodes.len() >= limit {
                graph.truncated = true;
                break;
            }
            let pos = graph.nodes.len();
            graph.seen.insert(id, pos);
            graph.nodes.push(Node {
                id,
                depth: 0,
                parent: None,
                reason: "changed",
                site: None,
            });
            queue.push_back(pos);
        }
        while let Some(parent) = queue.pop_front() {
            budget.check()?;
            let current = &graph.nodes[parent];
            let next = current.depth + 1;
            let mut edges = BTreeMap::new();
            for (mapper, _, _) in mappings.links(current.id.into()) {
                edges.insert(mapper, ("mapstruct", None));
            }
            graph.neighbors(&mut resolver, spring, current.id, &mut edges, budget)?;
            for (id, (reason, site)) in edges {
                if graph.seen.contains_key(&id) {
                    continue;
                }
                if next > depth {
                    graph.truncated = true;
                    break;
                }
                if graph.nodes.len() == limit {
                    graph.truncated = true;
                    return Ok(graph);
                }
                let pos = graph.nodes.len();
                graph.nodes.push(Node {
                    id,
                    depth: next,
                    parent: Some(parent),
                    reason,
                    site,
                });
                graph.seen.insert(id, pos);
                queue.push_back(pos);
            }
        }
        Ok(graph)
    }

    fn neighbors(
        &mut self,
        r: &mut Resolver<'_>,
        spring: &Spring,
        target: SymbolId,
        edges: &mut BTreeMap<SymbolId, (&'static str, Option<RefId>)>,
        budget: &Budget,
    ) -> Result<()> {
        let db = r.db;
        let symbol = db.symbol(target);
        let mut declarations = vec![target];
        if symbol.kind == Kind::Method {
            for (n, &id) in db.named(&symbol.name).iter().enumerate() {
                if n % 64 == 0 {
                    budget.check()?;
                }
                if id == target {
                    continue;
                }
                if r.overrides(id, target) {
                    edges.insert(id, ("override", None));
                } else if r.overrides(target, id) {
                    declarations.push(id);
                }
            }
        }
        for declaration in declarations {
            let usages = r.usages(declaration.into(), budget)?;
            self.ambiguous += usages.ambiguous.len();
            for site in usages.references {
                budget.check()?;
                let Some(owner) = owning_declaration(db, site) else {
                    continue;
                };
                if owner == target {
                    continue;
                }
                let reason = if declaration != target {
                    let possible = spring.dispatch(r, site, declaration, budget)?;
                    if !possible.contains(&target) {
                        continue;
                    }
                    "dispatch"
                } else {
                    match db.reference(site).kind {
                        UseKind::Type => "type",
                        UseKind::Value => "reference",
                        UseKind::New => "constructor",
                        UseKind::MethodRef => "methodReference",
                        UseKind::MethodLookup => "methodLookup",
                        UseKind::ClassLookup => "classLookup",
                        UseKind::Call => "call",
                    }
                };
                edges.entry(owner).or_insert((reason, Some(site)));
            }
        }
        Ok(())
    }

    pub fn path(&self, db: &Snapshot, mut position: usize) -> Vec<String> {
        let mut names = Vec::new();
        loop {
            let node = &self.nodes[position];
            names.push(db.signature(node.id));
            let Some(parent) = node.parent else { break };
            position = parent;
        }
        names.reverse();
        names
    }
}
