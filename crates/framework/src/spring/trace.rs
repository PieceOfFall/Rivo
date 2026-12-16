//! Breadth-first source trace. Static calls, candidate implementations and
//! selected injections remain distinguishable even in a cyclic call graph.
use super::Spring;
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{Direction, RefId, Resolver, SymbolId};
use serde_json::{Value, json};
use std::collections::{BTreeSet, VecDeque};

#[derive(Default)]
pub struct Trace {
    pub visited: BTreeSet<SymbolId>,
    pub edges: Vec<Value>,
    pub clients: Vec<Value>,
    pub truncated: bool,
}

impl Spring {
    pub fn trace(
        &self,
        r: &mut Resolver<'_>,
        handler: SymbolId,
        depth: usize,
        max_nodes: usize,
        budget: &Budget,
    ) -> Result<Trace> {
        let mut trace = Trace::default();
        let db = r.db;
        trace.visited.insert(handler);
        let mut queue = VecDeque::from([(handler, 0)]);
        while let Some((method, d)) = queue.pop_front() {
            budget.check()?;
            if let Some(routes) = self.clients.get(&method) {
                for route in routes {
                    trace.clients.push(route.describe(db));
                }
            }
            if d >= depth {
                continue;
            }
            for (callee, sites) in r.calls(method, Direction::Outgoing, budget)? {
                for site in sites {
                    let targets = self.dispatch(r, site, callee, budget)?;
                    let dep = self.injected_receiver(r, site);
                    if !trace.record(r, method, callee, site, "call", max_nodes) {
                        return Ok(trace);
                    }
                    if trace.visited.insert(callee) {
                        queue.push_back((callee, d + 1));
                    }
                    for target in targets {
                        let kind = if dep.is_some_and(|d| d.selected_id.is_some()) {
                            "injection"
                        } else {
                            "implementation"
                        };
                        if !trace.record(r, callee, target, site, kind, max_nodes) {
                            return Ok(trace);
                        }
                        if trace.visited.insert(target) {
                            queue.push_back((target, d + 1));
                        }
                    }
                }
            }
        }
        Ok(trace)
    }
}

impl Trace {
    fn record(
        &mut self,
        r: &Resolver<'_>,
        from: SymbolId,
        to: SymbolId,
        site: RefId,
        kind: &str,
        max: usize,
    ) -> bool {
        if self.edges.len() >= max.saturating_mul(4)
            || self.visited.len() >= max && !self.visited.contains(&to)
        {
            self.truncated = true;
            return false;
        }
        let db = r.db;
        let at = db.reference(site).at;
        let v = json!({"from":db.signature(from),"to":db.signature(to),"kind":kind,
            "filePath":db.path(site.file),"line":at.line,"column":at.column,
            "targetFile":db.path(to.file),"targetLine":db.symbol(to).at.line});
        self.edges.push(v);
        true
    }
}
