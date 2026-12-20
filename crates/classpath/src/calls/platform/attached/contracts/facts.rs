//! Per-caller expression types from paired SDK sources. A cache entry
//! never contains a project path, project symbol id or a dispatch decision.
use super::super::{Document, Origin, batch::Batch, bindings};
use super::{
    Budget, CallQualifier, Graph, HashMap, HashSet, Project, Resolver, Result, Session, Snapshot,
    ensure,
};
use rivo_syntax::UseKind;
use std::collections::BTreeMap;

const MAX_BYTES: usize = 3 << 20;
const MAX_FILES: usize = 4096;
const MAX_INPUT: usize = 96 << 20;

type Expression = (usize, CallQualifier);

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(in crate::calls::platform::attached) struct Facts {
    rows: HashMap<(u32, u32), Vec<Expression>>,
    #[serde(skip)]
    bytes: usize,
}

fn size(rows: &[Expression]) -> usize {
    64 + std::mem::size_of_val(rows)
        + rows
            .iter()
            .map(|(_, q)| match q {
                CallQualifier::Class(name, args) => {
                    name.len()
                        + args
                            .iter()
                            .map(|s| size_of::<String>() + s.len())
                            .sum::<usize>()
                }
                _ => 0,
            })
            .sum::<usize>()
}

impl Facts {
    pub(in crate::calls::platform::attached) fn check(&mut self, graph: &Graph) -> Option<()> {
        for (&(caller, name), rows) in &self.rows {
            graph.methods.get(caller as usize)?;
            self.bytes += size(rows);
            if !graph.has_name(name) || self.bytes > MAX_BYTES {
                return None;
            }
        }
        Some(())
    }

    pub(super) fn get(&self, caller: u32, name: u32) -> Option<&[Expression]> {
        self.rows.get(&(caller, name)).map(Vec::as_slice)
    }

    pub(super) fn collect(
        &mut self,
        session: &Session,
        project: &Project,
        name: u32,
        callers: impl Iterator<Item = u32>,
        budget: &Budget,
    ) -> Result<bool> {
        let graph = &session.data.graph;
        let mut missing = HashSet::new();
        let mut files = BTreeMap::new();
        for caller in callers {
            if !self.rows.contains_key(&(caller, name))
                && let Some(source) = session.source(graph.methods[caller as usize].owner)
            {
                missing.insert(caller);
                files.insert(&source.entry, source);
                ensure!(
                    files.len() <= MAX_FILES,
                    "SDK qualifier file limit exceeded"
                );
            }
        }
        if files.is_empty() {
            return Ok(false);
        }
        let origins = super::origin::Origins::new(session, name, &missing, budget)?;
        let mut bytes = 0;
        let mut total = 0;
        let mut added: HashMap<_, Vec<Expression>> = HashMap::new();
        let mut batch = Batch::new(budget, |location, _, source| {
            let db = Snapshot::for_navigation(vec![source], budget)?;
            let catalog = |class: &str| graph.owner_id(class.to_owned()).is_some();
            let mut resolver = Resolver::new(&db).with_type_catalog(&catalog);
            let mut keys = HashMap::new();
            let mut unresolved = Vec::new();
            let mut expressions = Vec::new();
            for &site in db.references_named(graph.text(name)) {
                budget.check()?;
                let reference = db.reference(site);
                let arity = match reference.kind {
                    UseKind::Call => reference.args.len(),
                    UseKind::MethodRef => usize::MAX,
                    _ => continue,
                };
                let Some((owner, expr)) = resolver.call_qualifier(site) else {
                    continue;
                };
                let mapped = *keys
                    .entry(owner)
                    .or_insert_with(|| graph.caller_key(&db, owner, &db.call_signature(owner)));
                let mut add = |key| {
                    if missing.contains(&key) {
                        if matches!(expr, CallQualifier::Unknown) {
                            unresolved.push(site);
                        }
                        expressions.push((key, arity, site, expr.clone()));
                    }
                };
                if let Some(key) = mapped {
                    add(key);
                } else {
                    for key in origins.callers(location, &db, owner, reference.at.line) {
                        add(key);
                    }
                }
            }
            let db = if unresolved.is_empty() {
                db
            } else {
                bindings::qualifier_inputs(session, project, location, db, &unresolved, budget)?
            };
            let mut resolver = Resolver::new(&db).with_type_catalog(&catalog);
            for (key, arity, site, mut expr) in expressions {
                if matches!(expr, CallQualifier::Unknown)
                    && let Some((_, result)) = resolver.call_qualifier(site)
                {
                    expr = result;
                }
                let entry = (arity, expr);
                bytes += size(std::slice::from_ref(&entry));
                ensure!(bytes <= MAX_BYTES, "SDK qualifier result limit exceeded");
                added.entry((key, name)).or_default().push(entry);
            }
            Ok(())
        })
        .qualifiers_for(graph.text(name));
        for loc in files.into_values() {
            budget.check()?;
            let data = session.catalog.archives.content(loc, budget)?;
            total += data.len();
            ensure!(total <= MAX_INPUT, "SDK qualifier input limit exceeded");
            if let Ok(text) = String::from_utf8(data) {
                batch.push(
                    Document {
                        location: loc.clone(),
                        text,
                    },
                    Origin::Compiled,
                )?;
            }
        }
        batch.finish()?;
        for key in missing {
            added.entry((key, name)).or_default();
        }
        let charge = added.values().map(|v| size(v)).sum::<usize>();
        ensure!(charge <= MAX_BYTES, "SDK qualifier cache limit exceeded");
        if self.bytes + charge > MAX_BYTES {
            self.rows.clear();
            self.bytes = 0;
        }
        self.rows.extend(added);
        self.bytes += charge;
        Ok(true)
    }
}
