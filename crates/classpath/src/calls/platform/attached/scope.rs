//! Resolve candidates with the Java type resolver. A text hit selects a
//! file to parse, never a callable. Only the resolved rows are retained.
use super::{Document, Index, Row, Session};
use crate::declarations::MAX_SYMBOLS;
use anyhow::{Context, Result, ensure};
use memchr::memmem::Finder;
use rivo_core::{Budget, Project};
use rivo_java::{Resolver, Snapshot, Source, SymbolId};
use rivo_syntax::{Kind, Lang, parse};
use std::sync::Arc;

// The SDK graph has at most 850,000 methods. Reserve a disjoint range
// for origins in the sorted source-only list. Recreate the same keys on
// treePath traversal without retaining parsed source units or method bodies.
const SOURCE: u32 = 1 << 31;
const _: () = assert!(super::MAX_FILES * MAX_SYMBOLS < SOURCE as usize);

impl Document {
    fn candidate(&self, finder: &Finder<'_>) -> bool {
        finder.find_iter(self.text.as_bytes()).any(|at| {
            let before = &self.text[..at];
            let after = &self.text[at + finder.needle().len()..];
            let letter = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '$');
            !before.ends_with(letter) && !after.starts_with(letter)
        })
    }

    fn parse(&self, budget: &Budget) -> Result<Source> {
        let unit = parse(Lang::Java, &self.text, budget)?;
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
    ) -> Result<Vec<Row>> {
        let graph = &session.data.graph;
        let mut files = Vec::new();
        let mut origins = Vec::new();
        let mut source_id = None;
        let name = if let Some(method) = graph.methods.get(key as usize) {
            let name = graph.text(method.name);
            if name.starts_with('<') {
                return Ok(vec![]);
            }
            name.to_owned()
        } else {
            let origin = key.checked_sub(SOURCE).context("Unknown SDK method")? as usize;
            let file = origin / MAX_SYMBOLS;
            let local = origin % MAX_SYMBOLS;
            let doc = self.documents.get(file).context("Unknown SDK source")?;
            let source = doc.parse(budget)?;
            let symbol = source
                .unit
                .symbols
                .get(local)
                .context("Unknown SDK source member")?;
            if !symbol.kind.callable() && !symbol.kind.is_type() {
                return Ok(vec![]);
            }
            let name = symbol.name.to_string();
            source_id = Some(SymbolId {
                file: 0,
                local: local as u32,
            });
            files.push(source);
            origins.push(file);
            name
        };
        if name.is_empty() {
            return Ok(vec![]);
        }
        // Following a source-only SDK declaration keeps the reference
        // search in its own file. Other source attachments do not make
        // the missing class visible on the runtime classpath.
        let finder = Finder::new(&name);
        let mut symbols = files.first().map_or(0, |f| f.unit.symbols.len());
        if source_id.is_none() {
            for (file, doc) in self.documents.iter().enumerate() {
                budget.check()?;
                if !doc.candidate(&finder) {
                    continue;
                }
                let source = doc.parse(budget)?;
                symbols += source.unit.symbols.len();
                ensure!(
                    symbols <= MAX_SYMBOLS,
                    "SDK source lookup exceeds symbol limit"
                );
                files.push(source);
                origins.push(file);
            }
        }
        if files.is_empty() {
            return Ok(vec![]);
        }
        let mut db = Snapshot::for_navigation(files, budget)?;
        if source_id.is_none() {
            if db.references_named(&name).is_empty() {
                return Ok(Vec::new());
            }
            db = super::bindings::resolve(session, db, graph.methods[key as usize], p, budget)?;
        }
        let target = source_id.or_else(|| {
            db.named(&name).iter().copied().find(|id| {
                id.file as usize >= origins.len()
                    && db.symbol(*id).kind == Kind::Method
                    && graph.key(&db, *id) == Some(key)
            })
        });
        let Some(target) = target else {
            return Ok(vec![]);
        };
        let mut resolver = Resolver::new(&db);
        let mut rows = Vec::new();
        for (caller, signature, usages) in resolver.library_callers(target, contract, budget)? {
            if let Some(&file) = origins.get(caller.file as usize) {
                rows.push(Row {
                    key: SOURCE + (file * MAX_SYMBOLS) as u32 + caller.local,
                    file,
                    signature,
                    usages,
                });
            }
        }
        Ok(rows)
    }
}
