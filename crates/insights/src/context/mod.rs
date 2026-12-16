//! Read-only maps and bounded excerpts for orientation before an edit.
mod project;
mod snippets;
use anyhow::{Result, ensure};
pub use project::project;
use rivo_core::{Budget, Project};
use rivo_framework::spring::Spring;
use rivo_java::{Direction, Resolver, Snapshot, SymbolId};
use rivo_syntax::Kind;
use serde_json::Value;
use std::collections::{BTreeSet, VecDeque};

pub struct Limits {
    pub chars: usize,
    pub snippets: usize,
    pub depth: usize,
}
#[derive(Clone, Copy)]
struct Pick {
    id: SymbolId,
    via: Option<SymbolId>,
    distance: usize,
    reason: &'static str,
}

pub fn smart(
    p: &Project,
    db: &Snapshot,
    spring: &Spring,
    target: SymbolId,
    limits: Limits,
    budget: &Budget,
) -> Result<Value> {
    ensure!(
        (1..=128_000).contains(&limits.chars)
            && (1..=80).contains(&limits.snippets)
            && limits.depth <= 4,
        "Invalid maxChars, maxSnippets or depth"
    );
    let mut r = Resolver::new(db);
    let mut selected = Vec::new();
    let mut seen = BTreeSet::from([target]);
    let mut queue = VecDeque::from([Pick {
        id: target,
        distance: 0,
        via: None,
        reason: "target",
    }]);
    let mut truncated = false;
    let mut ambiguous = 0;
    while let Some(pick) = queue.pop_front() {
        budget.check()?;
        selected.push(pick);
        if pick.distance == limits.depth {
            continue;
        }
        let id = pick.id;
        let kind = db.symbol(id).kind;
        let mut omitted = false;
        let mut add = |next: SymbolId, reason: &'static str| {
            if seen.contains(&next) {
                return;
            }
            if seen.len() == limits.snippets {
                truncated = true;
                return;
            }
            seen.insert(next);
            queue.push_back(Pick {
                id: next,
                distance: pick.distance + 1,
                via: Some(id),
                reason,
            });
        };
        let calls = kind.callable() || kind.is_type();
        if calls && !matches!(pick.reason, "caller" | "test") {
            let callees = r.calls(id, Direction::Outgoing, budget)?;
            for (callee, sites) in callees.iter().take(limits.snippets + 1) {
                // Default constructors can resolve to a type. Do not include
                // that entire class and every unrelated overload.
                if !db.symbol(*callee).kind.callable() {
                    continue;
                }
                add(*callee, "callee");
                omitted |= sites.len() > 8;
                for &site in sites.iter().take(8) {
                    let targets = spring.dispatch(&mut r, site, *callee, budget)?;
                    if targets.len() > 1 {
                        ambiguous += 1;
                    }
                    for target in targets {
                        add(target, "implementation");
                    }
                }
            }
            if pick.reason == "target" && (kind == Kind::Method || kind.is_type()) {
                for target in r.implementations(id, budget)? {
                    add(target, "implementation");
                }
            }
            if callees.len() > limits.snippets + 1 {
                omitted = true;
            }
        }
        if matches!(pick.reason, "target" | "caller") {
            let incoming = if calls {
                r.calls(id, Direction::Incoming, budget)?
                    .into_keys()
                    .collect::<BTreeSet<_>>()
            } else {
                let sites = r.usages(id.into(), budget)?;
                ambiguous += sites.ambiguous.len();
                sites
                    .references
                    .iter()
                    .filter_map(|&site| {
                        Some(SymbolId {
                            file: site.file,
                            local: db.reference(site).owner()?,
                        })
                    })
                    .collect()
            };
            for caller in incoming {
                if db.symbol(caller).kind.is_type() && !kind.is_type() {
                    continue;
                }
                let reason = if rivo_run::is_test(db.symbol(caller)) {
                    "test"
                } else {
                    "caller"
                };
                add(caller, reason);
            }
        }
        truncated |= omitted;
    }
    snippets::report(p, db, &selected, limits.chars, truncated, ambiguous, budget)
}
