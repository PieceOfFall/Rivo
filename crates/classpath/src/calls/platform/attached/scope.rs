//! Resolve candidates with the Java type resolver. A text hit selects a
//! file to parse, never a callable. Reuse is independent of resolution.
use super::super::graph::Method;
use super::{Document, HashSet, Index, Location, Origin, Row, Session, initializers};
use crate::declarations::MAX_SYMBOLS;
use anyhow::{Context, Result, ensure};
use memchr::memmem::Finder;
use rivo_core::{Budget, Project};
use rivo_java::{Resolver, Snapshot, Source, SymbolId};
use rivo_syntax::{Kind, parse_call_source, parse_qualifier_source};
use std::sync::Arc;

// The SDK graph has at most 850,000 methods. Reserve a disjoint range
// for origins in the sorted source-only list. Recreate the same keys on
// treePath traversal even if the source parse is no longer in memory.
pub(super) const SOURCE: u32 = 1 << 31;
const _: () = assert!(super::MAX_FILES * MAX_SYMBOLS < SOURCE as usize);

#[derive(Clone, Copy)]
pub(super) enum View<'a> {
    Full,
    Cached(&'a super::parsed::Parsed),
    Qualifier(&'a str),
}

impl Document {
    fn candidate(&self, finder: &Finder<'_>) -> bool {
        finder.find_iter(self.text.as_bytes()).any(|at| {
            let before = &self.text[..at];
            let after = &self.text[at + finder.needle().len()..];
            let letter = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '$');
            !before.ends_with(letter) && !after.starts_with(letter)
        })
    }

    pub(super) fn parse(&self, budget: &Budget) -> Result<Source> {
        self.parse_for(View::Full, budget)
    }

    pub(super) fn parse_for(&self, view: View<'_>, budget: &Budget) -> Result<Source> {
        let unit = match view {
            View::Qualifier(name) => parse_qualifier_source(&self.text, name, budget)?,
            View::Cached(parsed) => parsed.full(&self.text, budget)?,
            View::Full => parse_call_source(&self.text, budget)?,
        };
        ensure!(
            unit.symbols.len() <= MAX_SYMBOLS,
            "SDK source symbol limit exceeded"
        );
        Ok(Source {
            path: self.location.entry.clone(),
            unit: Arc::new(unit),
            bytes: self.text.len() as u64,
        })
    }
}

impl Index {
    pub(super) fn resolve(
        &self,
        session: &Session,
        key: u32,
        contract: bool,
        p: &Project,
        budget: &Budget,
        compiled: &[(u32, usize)],
    ) -> Result<Vec<Row>> {
        let mut query = Query {
            session,
            key,
            contract,
            p,
            budget,
            receivers: Vec::new(),
            initializers: initializers::Plan::new(session, compiled),
        };
        let graph = &session.data.graph;
        let mut rows = Vec::new();
        if let Some(method) = graph.methods.get(key as usize) {
            let name = graph.text(method.name);
            if !name.is_empty() && !name.starts_with('<') {
                query.detached(self, name, &mut rows)?;
                if !contract {
                    query.receivers = graph.receiver_sources(*method, budget)?;
                }
                query.compiled(self, *method, &mut rows)?;
            }
        } else {
            query.follow(self, &mut rows)?;
        }
        Ok(rows)
    }
}

struct Query<'a> {
    session: &'a Session,
    key: u32,
    contract: bool,
    p: &'a Project,
    budget: &'a Budget,
    initializers: initializers::Plan,
    receivers: Vec<u32>,
}

impl Query<'_> {
    // Following a detached declaration keeps the reference search in its
    // own file. No other source file can see this class at runtime.
    fn follow(&self, index: &Index, rows: &mut Vec<Row>) -> Result<()> {
        let origin = self.key.checked_sub(SOURCE).context("Unknown SDK method")? as usize;
        let file = origin / MAX_SYMBOLS;
        let local = origin % MAX_SYMBOLS;
        let doc = index.documents.get(file).context("Unknown SDK source")?;
        let source = doc.parse_for(View::Cached(&index.parsed), self.budget)?;
        let symbol = source
            .unit
            .symbols
            .get(local)
            .context("Unknown SDK source member")?;
        if symbol.name.is_empty() || !(symbol.kind.callable() || symbol.kind.is_type()) {
            return Ok(());
        }
        let name = symbol.name.clone();
        let id = SymbolId {
            file: 0,
            local: local as u32,
        };
        self.resolve(
            vec![source],
            &[Origin::Detached(file)],
            &name,
            Some(id),
            rows,
        )
    }

    fn detached(&self, index: &Index, name: &str, rows: &mut Vec<Row>) -> Result<()> {
        let finder = Finder::new(name);
        let mut files = Vec::new();
        let mut origins = Vec::new();
        let mut symbols = 0;
        for (file, doc) in index.documents.iter().enumerate() {
            self.budget.check()?;
            if !doc.candidate(&finder) {
                continue;
            }
            let source = doc.parse_for(View::Cached(&index.parsed), self.budget)?;
            symbols += source.unit.symbols.len();
            ensure!(
                symbols <= MAX_SYMBOLS,
                "SDK source lookup exceeds symbol limit"
            );
            files.push(source);
            origins.push(Origin::Detached(file));
        }
        self.resolve(files, &origins, name, None, rows)
    }

    fn select<'a>(&'a self, index: &'a Index, target: Method) -> Result<Vec<&'a Location>> {
        let mut selected = index
            .memo
            .by_name
            .get(&target.name)
            .into_iter()
            .flatten()
            .map(|&id| &index.conditional[id])
            .collect::<Vec<_>>();
        if !self.contract {
            let mut seen = selected.iter().copied().collect::<HashSet<_>>();
            for &owner in &self.receivers {
                if let Some(location) = self.session.source(owner)
                    && seen.insert(location)
                {
                    selected.push(location);
                    ensure!(
                        selected.len() <= super::MAX_FILES,
                        "Too many SDK source callers"
                    );
                }
            }
        }
        Ok(selected)
    }

    fn compiled(&self, index: &Index, target: Method, rows: &mut Vec<Row>) -> Result<()> {
        let name = self.session.data.graph.text(target.name);
        let mut files = Vec::new();
        let mut origins = Vec::new();
        let (mut bytes, mut symbols, mut total) = (0, 0, 0);
        let selected = self.select(index, target)?;
        let added = self
            .initializers
            .sources(self.session, &mut selected.iter().copied().collect());
        let mut init_bytes = 0;
        let candidates = selected.into_iter().map(|loc| (loc, None)).chain(
            added
                .into_iter()
                .map(|(loc, instance)| (loc, Some(instance))),
        );
        let mut batch = super::batch::Batch::new(self.budget, |location, origin, mut source| {
            // Use the same identity as declaration_in when the target
            // and caller share one compilation unit.
            source.path = self.session.source_path(self.p, location);
            if !files.is_empty()
                && (bytes + source.bytes > 768 << 10
                    || symbols + source.unit.symbols.len() > MAX_SYMBOLS)
            {
                self.resolve(std::mem::take(&mut files), &origins, name, None, rows)?;
                origins.clear();
                bytes = 0;
                symbols = 0;
            }
            symbols += source.unit.symbols.len();
            bytes += source.bytes;
            files.push(source);
            origins.push(origin);
            Ok(())
        })
        .with_cache(&index.parsed);
        for (location, initializer) in candidates {
            self.budget.check()?;
            let data = self
                .session
                .catalog
                .archives
                .content(location, self.budget)?;
            if initializer.is_some() {
                init_bytes += data.len();
                if init_bytes > initializers::MAX_BYTES {
                    break;
                }
            } else {
                total += data.len();
            }
            ensure!(
                total <= super::conditional::MAX_BYTES,
                "SDK source lookup limit exceeded"
            );
            let Ok(text) = String::from_utf8(data) else {
                continue;
            };
            let origin = if let Some(instance) = initializer {
                if !initializers::candidate(&text, name, instance) {
                    continue;
                }
                Origin::Initializer(None)
            } else {
                Origin::Compiled
            };
            batch.push(
                Document {
                    location: location.clone(),
                    text,
                },
                origin,
            )?;
        }
        batch.finish()?;
        self.resolve(files, &origins, name, None, rows)
    }

    fn resolve(
        &self,
        files: Vec<Source>,
        origins: &[Origin],
        name: &str,
        source_id: Option<SymbolId>,
        rows: &mut Vec<Row>,
    ) -> Result<()> {
        let Self {
            session,
            key,
            contract,
            p,
            budget,
            ..
        } = *self;
        let graph = &session.data.graph;
        if files.is_empty() {
            return Ok(());
        }
        let mut db = Snapshot::for_navigation(files, budget)?;
        if source_id.is_none() {
            if db.references_named(name).is_empty() {
                return Ok(());
            }
            db = super::bindings::resolve(
                session,
                db,
                graph.methods[key as usize],
                &self.receivers,
                p,
                budget,
            )?;
        }
        let target = source_id.or_else(|| {
            db.named(name)
                .iter()
                .copied()
                .find(|id| db.symbol(*id).kind == Kind::Method && graph.key(&db, *id) == Some(key))
        });
        let Some(target) = target else {
            return Ok(());
        };
        let mut resolver = Resolver::new(&db);
        let mut found = std::collections::BTreeMap::new();
        for (caller, signature, usages) in resolver.library_callers(target, contract, budget)? {
            if let Some(&location) = origins.get(caller.file as usize) {
                if !matches!(location, Origin::Detached(_)) {
                    self.initializers
                        .record(session, &db, caller, &signature, usages, &mut found);
                }
                let (key, signature) = match location {
                    Origin::Initializer(_) => continue,
                    Origin::Detached(file) => (
                        SOURCE + (file * MAX_SYMBOLS) as u32 + caller.local,
                        signature,
                    ),
                    Origin::Compiled => {
                        let Some(k) = graph.caller_key(&db, caller, &signature) else {
                            continue;
                        };
                        let member = graph.methods[k as usize];
                        let Some(name) = graph.signature(member) else {
                            continue;
                        };
                        (k, name)
                    }
                };
                rows.push(Row {
                    key,
                    location,
                    signature,
                    usages,
                });
            }
        }
        self.initializers.project(graph, found, rows);
        Ok(())
    }
}
