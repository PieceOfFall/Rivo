use super::source_refs::{Sites, SourceRef};
use super::{postings::Postings, search::Declarations};
use anyhow::{Context, Result};
use rivo_core::{Budget, Project};
use rivo_syntax::{Kind, Reference, Span, Symbol, Unit};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};

#[derive(Default, Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexStats {
    pub files: usize,
    pub source_bytes: u64,
    pub symbols: usize,
    pub references: usize,
    pub syntax_errors: usize,
    pub parsed: usize,
    pub loaded: usize,
    pub reused: usize,
    pub elapsed_ms: u64,
    pub incremental: bool,
    pub changed_files: usize,
    pub warnings: Vec<String>,
}
#[derive(Clone)]
pub struct Source {
    pub path: String,
    pub unit: Arc<Unit>,
    pub bytes: u64,
}
impl Source {
    pub fn checked_text(&self, p: &Project) -> Result<String> {
        let text = p.text(&self.path)?;
        anyhow::ensure!(
            blake3::hash(text.as_bytes()).as_bytes() == &self.unit.hash,
            "Source changed since indexing: {}. Retry after refreshing",
            self.path
        );
        Ok(text)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct SymbolId {
    pub file: u32,
    pub local: u32,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct RefId {
    pub file: u32,
    pub local: u32,
}

/// Symbol and reference ids are local to a single immutable snapshot.
pub struct Snapshot {
    pub files: Vec<Source>,
    pub stats: IndexStats,
    pub(super) releases: Arc<[Option<u16>]>,
    pub(super) containers: Arc<HashMap<String, Box<[u32]>>>,
    pub(crate) resolution: Arc<crate::resolve::ResolutionCache>,
    pub(super) fragments: super::fragments::Index,
    pub(super) paths: Arc<HashMap<String, u32>>,
    pub(super) by_name: Postings<SymbolId, Declarations>,
    pub(super) refs: Postings<RefId>,
    pub(super) source_refs: Postings<SourceRef>,
    pub(super) types: Postings<SymbolId>,
}
impl Snapshot {
    /// Ephemeral, read-only resolution scope for a source and selected library
    /// units. Dependencies never become writable members of the live index.
    pub fn for_navigation(files: Vec<Source>, budget: &Budget) -> Result<Self> {
        Self::build(files, IndexStats::default(), budget)
    }

    pub(super) fn build(
        files: Vec<Source>,
        mut stats: IndexStats,
        budget: &Budget,
    ) -> Result<Self> {
        let mut paths = HashMap::with_capacity(files.len());
        let mut by_name: HashMap<String, Declarations> = HashMap::new();
        let mut types: HashMap<String, Vec<SymbolId>> = HashMap::new();
        let mut refs: HashMap<String, Vec<RefId>> = HashMap::new();
        let mut sites = Sites::default();
        stats.files = files.len();
        for (file, source) in files.iter().enumerate() {
            budget.check()?;
            let file = file as u32;
            let unit = &source.unit;
            paths.insert(source.path.clone(), file);
            stats.source_bytes += source.bytes;
            stats.syntax_errors += unit.diagnostics.len();
            for (n, s) in unit.symbols.iter().enumerate() {
                if s.kind == Kind::Local {
                    continue;
                }
                stats.symbols += 1;
                let id = SymbolId {
                    file,
                    local: n as u32,
                };
                if !s.is_anonymous() {
                    by_name
                        .entry(s.name.clone())
                        .or_insert_with_key(|name| Declarations::new(name))
                        .ids
                        .push(id);
                }
                if s.kind.is_type() {
                    types.entry(unit.fqn(n)).or_default().push(id);
                }
            }
            sites.collect(file, unit, false, budget)?;
            stats.references += unit.refs.len();
            for (n, r) in unit.refs.iter().enumerate() {
                let id = RefId {
                    file,
                    local: n as u32,
                };
                if let Some(ids) = refs.get_mut(r.name.as_str()) {
                    ids.push(id)
                } else {
                    refs.insert(r.name.to_string(), vec![id]);
                }
            }
        }
        Ok(Self {
            files,
            stats,
            resolution: Default::default(),
            fragments: Default::default(),
            releases: Default::default(),
            containers: Arc::default(),
            paths: Arc::new(paths),
            by_name: by_name.into(),
            refs: refs.into(),
            source_refs: sites.finish(),
            types: types.into(),
        })
    }
    pub fn file(&self, path: &str) -> Result<u32> {
        self.paths
            .get(path)
            .copied()
            .with_context(|| format!("Source is not indexed: {path}"))
    }
    pub fn unit(&self, file: u32) -> &Unit {
        &self.files[file as usize].unit
    }
    pub fn path(&self, file: u32) -> &str {
        &self.files[file as usize].path
    }
    pub fn symbol(&self, id: SymbolId) -> &Symbol {
        &self.unit(id.file).symbols[id.local as usize]
    }
    /// Expression links in a cached unit are byte offsets, independent of
    /// the order in which the syntax tree was visited.
    pub fn reference_at(&self, file: u32, start: u32) -> Option<RefId> {
        let local = self
            .unit(file)
            .refs
            .binary_search_by_key(&start, |r| r.at.start)
            .ok()?;
        Some(RefId {
            file,
            local: local as u32,
        })
    }
    pub fn reference(&self, id: RefId) -> &Reference {
        &self.unit(id.file).refs[id.local as usize]
    }
    pub fn named(&self, name: &str) -> &[SymbolId] {
        self.by_name.get(name)
    }
    pub fn references_named(&self, name: &str) -> &[RefId] {
        self.refs.get(name)
    }
    /// Initial and incremental reference lists are in file and source order.
    pub fn file_references_named(&self, file: u32, name: &str) -> &[RefId] {
        let sites = self.references_named(name);
        let start = sites.partition_point(|r| r.file < file);
        &sites[start..sites.partition_point(|r| r.file <= file)]
    }
    pub fn types_named(&self, fqn: &str) -> &[SymbolId] {
        self.types.get(fqn)
    }
    pub fn fqn(&self, id: SymbolId) -> String {
        self.unit(id.file).fqn(id.local as usize)
    }
    /// JVM binary names separate nested classes with a dollar. Source lookups
    /// and refactorings continue to use canonical names.
    pub fn binary_name(&self, id: SymbolId) -> String {
        let fqn = self.fqn(id);
        let package = &self.unit(id.file).package;
        let local = fqn.strip_prefix(&format!("{package}.")).unwrap_or(&fqn);
        format!(
            "{}{}",
            &fqn[..fqn.len() - local.len()],
            local.replace('.', "$")
        )
    }
    pub fn signature(&self, id: SymbolId) -> String {
        self.unit(id.file).signature(id.local as usize)
    }
    pub fn symbols(&self) -> impl Iterator<Item = SymbolId> + '_ {
        self.files.iter().enumerate().flat_map(|(file, f)| {
            f.unit
                .symbols
                .iter()
                .enumerate()
                .filter(|(_, s)| s.kind != Kind::Local && !s.is_anonymous())
                .map(move |(local, _)| SymbolId {
                    file: file as u32,
                    local: local as u32,
                })
        })
    }
    pub fn position(&self, file: u32, span: Span, name: &str) -> Value {
        json!({"filePath":self.path(file),"startLine":span.line,"startColumn":span.column,"endLine":span.line,"endColumn":span.column+name.encode_utf16().count() as u32})
    }
    pub fn describe(&self, id: SymbolId) -> Value {
        let s = self.symbol(id);
        json!({"symbol":self.signature(id),"name":s.name,"kind":s.kind,"type":s.ty,"filePath":self.path(id.file),"line":s.at.line,"column":s.at.column})
    }
}

impl Snapshot {
    /// Re-parse the affected sources for a proposed edit without modifying the
    /// live index. File ids are stable within the overlay.
    pub fn overlay<'a>(
        &self,
        replacements: impl IntoIterator<Item = (u32, &'a str)>,
        budget: &Budget,
    ) -> Result<Self> {
        let mut files = self.files.clone();
        for (file, text) in replacements {
            budget.check()?;
            let src = files
                .get_mut(file as usize)
                .context("No such source file")?;
            let unit = rivo_syntax::parse_project(src.unit.lang, text, budget)?;
            src.unit = Arc::new(unit);
            src.bytes = text.len() as u64;
        }
        self.reconcile(files, IndexStats::default(), budget)
    }
}
