//! Attribute binary initializer calls to declarations in the matching Java
//! source. The compiler emits one static method and copies instance
//! initializers into every constructor that invokes the superclass directly.
mod filter;
use super::super::graph::Graph;
use super::{Location, Origin, Row, Session};
pub(super) use filter::candidate;
use rivo_java::{ExternalCall, Snapshot, SymbolId};
use rivo_syntax::Kind;
use std::collections::{BTreeMap, HashSet};

/// A field or source block does not expand to callers of its JVM constructor.
pub(in crate::calls::platform) const LEAF: u32 = u32::MAX;
const MAX_CLASSES: usize = 256;
pub(super) const MAX_BYTES: usize = 6 << 20;

#[derive(Default)]
pub(super) struct Plan(BTreeMap<u32, Binary>);

#[derive(Default)]
struct Binary {
    anchor: u32,
    static_calls: usize,
    constructors: BTreeMap<u32, usize>,
}

#[derive(Default)]
pub(super) struct Declarations {
    fields: Vec<(String, usize, Option<u32>)>,
    static_calls: usize,
    instance_calls: usize,
    blocks: usize,
    constructors: BTreeMap<u32, usize>,
    uncertain: bool,
}

pub(super) fn owner(graph: &Graph, key: u32) -> Option<u32> {
    let m = graph.methods.get(key as usize)?;
    matches!(graph.text(m.name), "<clinit>" | "<init>").then_some(m.owner)
}

impl Plan {
    pub(super) fn new(session: &Session, calls: &[ExternalCall]) -> Self {
        let graph = &session.data.graph;
        let mut plan = Self::default();
        for call in calls {
            let Some(id) = owner(graph, call.key) else {
                continue;
            };
            if graph.anonymous(id) || session.source(id).is_none() {
                continue;
            }
            if plan.0.len() >= MAX_CLASSES && !plan.0.contains_key(&id) {
                continue;
            }
            let counts = plan.0.entry(id).or_default();
            counts.anchor = call.key;
            if graph.text(graph.methods[call.key as usize].name) == "<clinit>" {
                counts.static_calls = call.usages;
            } else {
                counts.constructors.insert(call.key, call.usages);
            }
        }
        plan
    }

    pub(super) fn sources<'a>(
        &self,
        session: &'a Session,
        seen: &mut HashSet<&'a Location>,
    ) -> Vec<(&'a Location, bool)> {
        let mut files = Vec::new();
        // Multiple classes can share a source. Prefer the broader scan
        // even if a sibling only has static calls.
        for instance in [true, false] {
            for (&id, counts) in &self.0 {
                if counts.constructors.is_empty() != instance
                    && let Some(loc) = session.source(id)
                    && seen.insert(loc)
                {
                    files.push((loc, instance));
                }
            }
        }
        files
    }

    pub(super) fn record(
        &self,
        session: &Session,
        db: &Snapshot,
        caller: SymbolId,
        signature: &str,
        usages: usize,
        found: &mut BTreeMap<u32, Declarations>,
    ) {
        if self.0.is_empty() {
            return;
        }
        let graph = &session.data.graph;
        let symbol = db.symbol(caller);
        let class = if symbol.kind.is_type() {
            caller
        } else if matches!(
            symbol.kind,
            Kind::Field | Kind::Constant | Kind::Constructor
        ) {
            let Some(id) = db.owner_type(caller) else {
                return;
            };
            id
        } else {
            return;
        };
        let Some(id) = graph.class_key(db, class) else {
            return;
        };
        if !self.0.contains_key(&id) {
            return;
        }
        let sites = found.entry(id).or_default();
        match symbol.kind {
            Kind::Constructor => {
                if let Some(k) = graph.caller_key(db, caller, signature) {
                    sites.constructors.insert(k, usages);
                } else {
                    sites.uncertain = true;
                }
            }
            Kind::Field | Kind::Constant => {
                if symbol.has_flag("static") || symbol.kind == Kind::Constant {
                    sites.static_calls += usages;
                } else {
                    sites.instance_calls += usages;
                }
                sites
                    .fields
                    .push((signature.to_owned(), usages, Some(caller.local)));
            }
            _ => sites.blocks += usages,
        }
    }

    pub(super) fn project(
        &self,
        graph: &Graph,
        found: BTreeMap<u32, Declarations>,
        rows: &mut Vec<Row>,
    ) {
        for (id, sites) in found {
            let binary = &self.0[&id];
            if sites.uncertain
                || (sites.blocks == 0 && sites.fields.is_empty())
                || !binary.agrees(&sites)
            {
                continue;
            }
            for (key, usages) in sites.constructors {
                if let Some(signature) = graph.signature(graph.methods[key as usize]) {
                    rows.push(Row {
                        location: Origin::Compiled,
                        key,
                        signature,
                        usages,
                    });
                }
            }
            let mut fields = sites.fields;
            if sites.blocks != 0 {
                fields.push((
                    graph
                        .owner_name(id)
                        .unwrap_or_else(|| graph.text(id).replace(['/', '$'], ".")),
                    sites.blocks,
                    None,
                ));
            }
            rows.extend(fields.into_iter().map(|(signature, usages, field)| Row {
                location: Origin::Initializer(field),
                key: binary.anchor,
                signature,
                usages,
            }));
        }
    }
}

impl Binary {
    /// Require all static writes and explicit constructor calls to balance.
    /// Remaining block calls are either shared by all direct constructors
    /// or absent in a constructor delegating through this(...).
    fn agrees(&self, sites: &Declarations) -> bool {
        let Some(static_blocks) = self.static_calls.checked_sub(sites.static_calls) else {
            return false;
        };
        let Some(blocks) = sites.blocks.checked_sub(static_blocks) else {
            return false;
        };
        let shared = sites.instance_calls + blocks;
        if sites
            .constructors
            .keys()
            .any(|k| !self.constructors.contains_key(k))
        {
            return false;
        }
        let mut seen = false;
        for (key, count) in &self.constructors {
            let explicit = sites.constructors.get(key).copied().unwrap_or_default();
            if *count == explicit + shared {
                seen = true;
            } else if *count != explicit {
                return false;
            }
        }
        shared == 0 || seen
    }
}
