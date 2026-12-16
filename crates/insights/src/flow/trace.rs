use super::{
    Analysis,
    graph::{Edge, Key, Transition},
};
use anyhow::{Result, ensure};
use rivo_java::RefId;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

impl Analysis<'_> {
    pub(super) fn walk(&mut self, root: Key) -> Result<Value> {
        let db = self.resolver.db;
        let mut queue = VecDeque::from([(root, Vec::<RefId>::new(), 0)]);
        let mut seen = BTreeMap::from([((root, Vec::new()), 0)]);
        let mut edges = BTreeSet::new();
        let mut opaque = BTreeSet::new();
        let mut nodes = vec![];
        while let Some((key, stack, depth)) = queue.pop_front() {
            self.budget.check()?;
            self.expand(key, !stack.is_empty())?;
            let index = nodes.len();
            let mut data = key.describe(db, &self.graph);
            if let Key::Call(id) = key
                && self.graph.opaque.contains(&id)
            {
                opaque.insert(id);
            }
            data["id"] = json!(index);
            data["distance"] = json!(depth);
            if let Some(&id) = stack.last() {
                data["callSite"] = db.reference_position(id);
            }
            nodes.push(data);
            let neighbors = if self.limits.forward {
                &self.graph.forward
            } else {
                &self.graph.backward
            };
            let Some(steps) = neighbors.get(&key) else {
                continue;
            };
            for &e in steps {
                self.budget.check()?;
                let Some(context) = advance(e, &stack, self.limits.forward) else {
                    continue;
                };
                let next = if self.limits.forward { e.to } else { e.from };
                let state = (next, context);
                let next_id = if let Some(&id) = seen.get(&state) {
                    id
                } else {
                    if depth >= self.limits.depth || seen.len() >= self.limits.nodes {
                        self.graph.truncated = true;
                        continue;
                    }
                    let id = seen.len();
                    seen.insert(state.clone(), id);
                    queue.push_back((next, state.1, depth + 1));
                    id
                };
                let (from, to) = if self.limits.forward {
                    (index, next_id)
                } else {
                    (next_id, index)
                };
                if edges.len() >= 5000 {
                    self.graph.truncated = true;
                    break;
                }
                edges.insert((from, to, e.kind, e.place, e.conditional));
            }
        }
        let edges = edges
            .into_iter()
            .map(|(from, to, kind, place, conditional)| {
                json!({
                    "from":from,"to":to,"kind":kind,"conditional":conditional,
                    "filePath":db.path(place.file),"line":place.line,"column":place.column
                })
            })
            .collect::<Vec<_>>();
        let direction = if self.limits.forward {
            "forward"
        } else {
            "backward"
        };
        let result = json!({"direction":direction,"nodes":nodes,"edges":edges,
            "filesAnalyzed":self.inspected.len(),"opaqueCalls":opaque.len(),"truncated":self.graph.truncated});
        ensure!(
            serde_json::to_vec(&result)?.len() <= 4 * 1024 * 1024,
            "Reduce data flow limits"
        );
        Ok(result)
    }
}

/// A return from a nested call can only reach the site that supplied its
/// arguments. At the root all matching callers remain potential contexts.
fn advance(e: Edge, stack: &[RefId], forward: bool) -> Option<Vec<RefId>> {
    let mut next = stack.to_owned();
    match (e.transition, forward) {
        (Transition::Local, _) => {}
        (Transition::Argument(id), true) | (Transition::Result(id), false) => next.push(id),
        (Transition::Argument(id), false) | (Transition::Result(id), true) => {
            if let Some(frame) = next.pop()
                && frame != id
            {
                return None;
            }
        }
    }
    Some(next)
}
