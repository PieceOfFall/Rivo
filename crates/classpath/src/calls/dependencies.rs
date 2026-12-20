//! Search ordinary Java library attachments one compilation unit at a
//! time. Declarations in that unit are lexical candidates, while other
//! files see the compiled API. No library body enters the project index.
mod scope;
use super::Catalog;
use crate::{
    archive::Location,
    declarations::{MAX_BYTES, MAX_ENTRY, MAX_SYMBOLS, relative},
    source_signature::Signatures,
};
use anyhow::{Context, Result, ensure};
use memchr::memmem::Finder;
use rivo_core::{Budget, Project};
use rivo_java::{CallKey, ExternalCall, Resolver, Snapshot, Source, SymbolId};
use rivo_syntax::parse_call_source;
use std::{collections::HashMap, sync::Arc};

// The SDK has its own key space above bit 30, outgoing overrides use bit
// 29. Source-only callers must also survive treePath traversal and cycles.
const FIRST: u32 = 1 << 28;
const MAX_DOCUMENTS: usize = 4096;
const MAX_INPUT: usize = 48 << 20;
const _: () = assert!(MAX_DOCUMENTS * MAX_SYMBOLS <= FIRST as usize);

struct Document {
    location: Location,
    text: String,
    source: Option<Source>,
}

pub(super) struct Session {
    catalog: Arc<Catalog>,
    documents: Vec<Document>,
    bytes: u64,
    symbols: usize,
    bound: HashMap<u32, SymbolId>,
}

impl Session {
    pub fn owns(key: u32) -> bool {
        (FIRST..FIRST * 2).contains(&key)
    }

    pub fn key(&self, key: u32) -> CallKey {
        self.bound
            .get(&key)
            .copied()
            .map_or(CallKey::External(key), CallKey::Symbol)
    }

    pub fn new(catalog: Arc<Catalog>, budget: &Budget) -> Result<Self> {
        let mut documents = Vec::new();
        let mut input = 0;
        let archives = &catalog.archives;
        if !catalog.library_binaries.is_empty() {
            for (i, (_, loc)) in catalog.classes.iter().enumerate() {
                if i % 256 == 0 {
                    budget.check()?;
                }
                if !loc.entry.ends_with(".java") || archives.roots[loc.root].sdk() {
                    continue;
                }
                let bytes = archives.content(loc, budget)?;
                input += bytes.len();
                ensure!(
                    documents.len() < MAX_DOCUMENTS
                        && input <= MAX_INPUT
                        && bytes.len() as u64 <= MAX_ENTRY,
                    "Dependency source lookup exceeds input limits"
                );
                if let Ok(text) = String::from_utf8(bytes) {
                    documents.push(Document {
                        location: loc.clone(),
                        text,
                        source: None,
                    });
                }
            }
        }
        Ok(Self {
            catalog,
            documents,
            bytes: 0,
            symbols: 0,
            bound: HashMap::new(),
        })
    }

    fn source(&mut self, index: usize, project: &Project, budget: &Budget) -> Result<Source> {
        let doc = &mut self.documents[index];
        if let Some(source) = &doc.source {
            return Ok(source.clone());
        }
        self.bytes += doc.text.len() as u64;
        ensure!(
            self.bytes <= MAX_BYTES,
            "Dependency source lookup exceeds byte limit"
        );
        let unit = parse_call_source(&doc.text, budget)?;
        self.symbols += unit.symbols.len();
        ensure!(
            self.symbols <= MAX_SYMBOLS,
            "Dependency source lookup exceeds symbol limit"
        );
        let loc = &doc.location;
        let root = &self.catalog.archives.roots[loc.root];
        let source = Source {
            path: format!("{}!/{}", relative(project.root(), &root.path), loc.entry),
            unit: Arc::new(unit),
            bytes: doc.text.len() as u64,
        };
        doc.source = Some(source.clone());
        Ok(source)
    }

    pub fn callers(
        &mut self,
        db: &Snapshot,
        target: CallKey,
        project: &Project,
        budget: &Budget,
    ) -> Result<Vec<ExternalCall>> {
        let mut out = Vec::new();
        if self.documents.is_empty() {
            return Ok(out);
        }
        match target {
            CallKey::RecordAccessor(..) => return Ok(out),
            CallKey::Symbol(id) => {
                let name = &db.symbol(id).name;
                let finder = Finder::new(name);
                let scope = scope::Declarations::new(db, id, budget)?;
                for index in 0..self.documents.len() {
                    budget.check()?;
                    if finder.find(self.documents[index].text.as_bytes()).is_none() {
                        continue;
                    }
                    let doc = self.source(index, project, budget)?;
                    if !doc.unit.refs.iter().any(|r| r.name == *name) {
                        continue;
                    }
                    let Some((view, root)) = scope.bind(&self.catalog, project, doc, budget)?
                    else {
                        continue;
                    };
                    self.rows(db, &view, root, index, &mut out, budget)?;
                }
            }
            CallKey::External(key) => {
                let offset = key
                    .checked_sub(FIRST)
                    .context("Unknown dependency caller")? as usize;
                let index = offset / MAX_SYMBOLS;
                let doc = self
                    .documents
                    .get(index)
                    .and_then(|d| d.source.as_ref())
                    .context("Unknown attachment")?;
                let root = SymbolId {
                    file: 0,
                    local: (offset % MAX_SYMBOLS) as u32,
                };
                let view = Snapshot::for_navigation(vec![doc.clone()], budget)?;
                self.rows(db, &view, root, index, &mut out, budget)?;
            }
        }
        Ok(out)
    }

    fn rows(
        &mut self,
        db: &Snapshot,
        scope: &Snapshot,
        target: SymbolId,
        index: usize,
        out: &mut Vec<ExternalCall>,
        budget: &Budget,
    ) -> Result<()> {
        for (caller, signature, usages) in
            Resolver::new(scope).library_callers(target, false, budget)?
        {
            if caller.file != 0 {
                continue;
            }
            let key = FIRST + (index * MAX_SYMBOLS) as u32 + caller.local;
            if let Some(binary) = self.compiled(db, scope, caller, index) {
                self.bound.insert(key, binary);
            }
            out.push(ExternalCall {
                key,
                signature,
                file_path: scope.path(0).to_owned(),
                usages,
            });
        }
        Ok(())
    }

    /// Rejoin the project-facing tree for a matched compiled caller so
    /// that the next step can see both project and library references.
    fn compiled(
        &self,
        db: &Snapshot,
        scope: &Snapshot,
        caller: SymbolId,
        index: usize,
    ) -> Option<SymbolId> {
        let name = scope.fqn(scope.owner_type(caller)?);
        let [owner] = db.types_named(&name) else {
            return None;
        };
        let binary = db.unit(owner.file);
        let loc = self.catalog.get(binary.binary_source.as_deref()?)?;
        if loc != &self.documents[index].location {
            return None;
        }
        let symbol = scope.symbol(caller);
        let signatures = Signatures::new(&self.catalog, scope.unit(caller.file))
            .with_version(binary.binary_version);
        binary.binary_methods.iter().find_map(|m| {
            let method = &binary.symbols[m.local as usize];
            (symbol.kind == method.kind
                && symbol.name == method.name
                && signatures.matches(symbol, &m.descriptor))
            .then_some(SymbolId {
                file: owner.file,
                local: m.local,
            })
        })
    }
}
