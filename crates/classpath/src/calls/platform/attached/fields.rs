//! A field in an attached source belongs to the compilation unit, not
//! to a JVM method. Intern it only for the duration of one tree traversal.
//! Its persistent identity is a source owner and a checked symbol index.
use super::{Document, Session, initializers, scope};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{ExternalCall, Resolver, Snapshot, SymbolId};
use rivo_syntax::Kind;
use std::collections::HashMap;

// Compiled callers are bounded by 850,000 methods. Detached source files
// use the upper half of u32. Reserve a disjoint range for attached fields.
const FIRST: u32 = 1 << 30;
const LIMIT: usize = 65_536;
const _: () = assert!(FIRST > 850_000 && FIRST + (LIMIT as u32) < scope::SOURCE);

#[derive(Default)]
pub(in crate::calls::platform) struct Slots {
    slots: Vec<(u32, u32)>,
    ids: HashMap<(u32, u32), u32>,
}
impl Slots {
    pub(super) fn intern(&mut self, owner: u32, local: u32) -> Result<u32> {
        if let Some(&key) = self.ids.get(&(owner, local)) {
            return Ok(key);
        }
        ensure!(
            self.slots.len() < LIMIT,
            "Too many SDK fields in a call tree"
        );
        let key = FIRST + self.slots.len() as u32;
        self.slots.push((owner, local));
        self.ids.insert((owner, local), key);
        Ok(key)
    }
}

pub(in crate::calls::platform) fn is_field(key: u32) -> bool {
    (FIRST..scope::SOURCE).contains(&key)
}

impl Session {
    pub(in crate::calls::platform) fn field_callers(
        &self,
        key: u32,
        project: &Project,
        budget: &Budget,
    ) -> Result<Vec<ExternalCall>> {
        budget.check()?;
        let (owner, local) = self
            .fields
            .lock()
            .slots
            .get((key - FIRST) as usize)
            .copied()
            .context("Unknown SDK field")?;
        let location = self.source(owner).context("Missing SDK field source")?;
        let bytes = self.catalog.archives.content(location, budget)?;
        let doc = Document {
            location: location.clone(),
            text: String::from_utf8(bytes)?,
        };
        let source = doc.parse(budget)?;
        let row = source
            .unit
            .symbols
            .get(local as usize)
            .context("Unknown SDK field declaration")?;
        ensure!(
            matches!(row.kind, Kind::Field | Kind::Constant),
            "Invalid SDK field declaration"
        );
        let db = Snapshot::for_navigation(vec![source], budget)?;
        let target = SymbolId { file: 0, local };
        let mut resolver = Resolver::new(&db);
        let path = self.source_path(project, location);
        let graph = &self.data.graph;
        let mut result = Vec::new();
        let mut bytes = 0;
        for (caller, signature, usages) in resolver.library_callers(target, false, budget)? {
            budget.check()?;
            bytes += path.len() + signature.len();
            ensure!(
                bytes <= 8 << 20 && result.len() < LIMIT,
                "SDK field hierarchy exceeds limits"
            );
            let key = match db.symbol(caller).kind {
                Kind::Field | Kind::Constant => self.fields.lock().intern(owner, caller.local)?,
                Kind::Method | Kind::Constructor => graph
                    .caller_key(&db, caller, &signature)
                    .unwrap_or(initializers::LEAF),
                _ => initializers::LEAF,
            };
            result.push(ExternalCall {
                key,
                file_path: path.clone(),
                signature,
                usages,
            });
        }
        Ok(result)
    }
}
