use super::Analysis;
use anyhow::Result;
use rivo_java::{Definition, RefId, Snapshot};
use rivo_syntax::Kind;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, Ord, PartialOrd, PartialEq, Eq)]
pub(super) struct Place {
    pub file: u32,
    pub line: u32,
    pub column: u32,
}
impl Place {
    pub(super) fn at(db: &Snapshot, site: RefId) -> Self {
        let pos = db.reference(site).at;
        Self {
            file: site.file,
            line: pos.line,
            column: pos.column,
        }
    }
}

#[derive(Debug, Clone, Copy, Ord, PartialOrd, PartialEq, Eq)]
pub(super) enum Key {
    Value(Definition),
    Write(Definition, Place),
    Call(RefId),
    Literal(Place),
}
impl Key {
    pub fn file(self) -> u32 {
        match self {
            Self::Value(d) => d.symbol.file,
            Self::Write(_, site) | Self::Literal(site) => site.file,
            Self::Call(id) => id.file,
        }
    }
    pub fn describe(self, db: &Snapshot, graph: &Graph) -> Value {
        let (kind, name, symbol, pos) = match self {
            Self::Value(d) | Self::Write(d, _) => {
                let s = db.symbol(d.symbol);
                let span = db.definition_span(d);
                let mut point = Place {
                    file: d.symbol.file,
                    line: span.line,
                    column: span.column,
                };
                let kind = match self {
                    Self::Write(_, place) => {
                        point = place;
                        "write"
                    }
                    _ if d.parameter.is_some() => "parameter",
                    _ if s.kind.callable() => "return",
                    _ if s.kind == Kind::Local => "local",
                    _ => "field",
                };
                (
                    kind,
                    db.definition_name(d),
                    Some(db.signature(d.symbol)),
                    point,
                )
            }
            Self::Call(id) => {
                let kind = if graph.opaque.contains(&id) {
                    "externalCall"
                } else {
                    "call"
                };
                (
                    kind,
                    db.reference(id).name.as_str(),
                    graph.calls.get(&id).map(|id| db.signature(*id)),
                    Place::at(db, id),
                )
            }
            Self::Literal(place) => ("literal", "", None, place),
        };
        json!({"kind":kind,"name":name,"symbol":symbol,"filePath":db.path(pos.file),
            "line":pos.line,"column":pos.column})
    }
}
#[derive(Clone, Copy, Debug, PartialOrd, Ord, Eq, PartialEq)]
pub(super) enum Transition {
    Local,
    Argument(RefId),
    Result(RefId),
}

#[derive(Clone, Copy, Debug, PartialOrd, Ord, Eq, PartialEq)]
pub(super) struct Edge {
    pub from: Key,
    pub to: Key,
    pub place: Place,
    pub kind: &'static str,
    pub conditional: bool,
    pub transition: Transition,
}

#[derive(Default)]
pub(super) struct Graph {
    pub forward: BTreeMap<Key, Vec<Edge>>,
    pub backward: BTreeMap<Key, Vec<Edge>>,
    pub reads: BTreeMap<RefId, Key>,
    pub calls: BTreeMap<RefId, rivo_java::SymbolId>,
    pub opaque: BTreeSet<RefId>,
    pub truncated: bool,
    count: usize,
}

impl Graph {
    pub fn push(&mut self, edge: Edge) {
        if self.count >= 60_000 {
            self.truncated = true;
            return;
        }
        self.forward.entry(edge.from).or_default().push(edge);
        self.backward.entry(edge.to).or_default().push(edge);
        self.count += 1;
    }
}

impl Analysis<'_> {
    pub(super) fn reserve(&mut self, file: u32) -> bool {
        if self.inspected.contains(&file) {
            return true;
        }
        let bytes = self.resolver.db.files[file as usize].bytes;
        if self.inspected.len() >= self.limits.files || self.bytes + bytes > 12 * 1024 * 1024 {
            self.graph.truncated = true;
            return false;
        }
        self.inspected.insert(file);
        self.bytes += bytes;
        true
    }
    pub(super) fn load(&mut self, file: u32) -> Result<()> {
        self.budget.check()?;
        if self.loaded.contains(&file) || !self.reserve(file) {
            return Ok(());
        }
        let db = self.resolver.db;
        let source = &db.files[file as usize];
        self.loaded.insert(file);
        let text = source.checked_text(self.project)?;
        super::extract::collect(file, &text, self)
    }

    pub(super) fn expand(&mut self, key: Key, inside: bool) -> Result<()> {
        self.load(key.file())?;
        let Key::Value(d) = key else { return Ok(()) };
        let s = self.resolver.db.symbol(d.symbol);
        let field = matches!(s.kind, Kind::Field | Kind::Constant);
        let needs_callers =
            s.kind.callable() && (d.parameter.is_some() != self.limits.forward) && !inside;
        if !(field || needs_callers) || !self.expanded.insert(d) {
            return Ok(());
        }
        let family = self.resolver.method_family(d.symbol, self.budget)?;
        for id in family {
            let usages = self.resolver.usages(id.into(), self.budget)?;
            for site in usages.references {
                self.load(site.file)?;
                if self.graph.truncated {
                    break;
                }
            }
        }
        Ok(())
    }
}
