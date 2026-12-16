use super::Definition;
use crate::{Snapshot, SymbolId};
use anyhow::{Context, Result, bail, ensure};
use rivo_syntax::{Kind, Span};

impl Snapshot {
    /// Both a full name and a previously rendered signature are accepted.
    /// A suffix is allowed only when it identifies one target.
    pub fn lookup(&self, query: &str) -> Result<SymbolId> {
        let compact = query
            .split_whitespace()
            .collect::<String>()
            .replace('$', ".");
        let name = compact.split('(').next().unwrap_or_default();
        ensure!(!name.is_empty(), "Empty symbol name");
        let short = name.rsplit('.').next().unwrap_or(name);
        let qualified_suffix = format!(".{name}");
        let mut ids = Vec::new();
        for &id in self.named(short) {
            let fqn = self.fqn(id);
            if fqn != name && !fqn.ends_with(&qualified_suffix) {
                continue;
            }
            if compact.contains('(') {
                let sig = self.signature(id).split_whitespace().collect::<String>();
                if !sig.ends_with(&compact) {
                    continue;
                }
            } else if self.symbol(id).kind == Kind::Constructor {
                continue;
            }
            ids.push(id)
        }
        self.disambiguate(query, &ids)
    }
    pub fn lookup_in(&self, path: &str, query: &str) -> Result<SymbolId> {
        let file = self.file(path)?;
        let ids: Vec<_> = self
            .unit(file)
            .symbols
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let id = SymbolId {
                    file,
                    local: i as u32,
                };
                (s.kind != Kind::Constructor && (s.name == query || self.signature(id) == query))
                    .then_some(id)
            })
            .collect();
        self.disambiguate(query, &ids)
    }
    fn disambiguate(&self, q: &str, ids: &[SymbolId]) -> Result<SymbolId> {
        match ids {
            [id] => Ok(*id),
            [] => bail!("Symbol not found: {q}"),
            _ => bail!(
                "Ambiguous symbol {q}. Specify an exact signature:\n{}",
                ids.iter()
                    .take(32)
                    .map(|&id| self.signature(id))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        }
    }
    pub fn definition_span(&self, d: Definition) -> Span {
        let symbol = self.symbol(d.symbol);
        d.parameter
            .and_then(|p| symbol.params.get(p as usize))
            .map_or(symbol.at, |p| p.at)
    }
    pub fn definition_name(&self, d: Definition) -> &str {
        let symbol = self.symbol(d.symbol);
        d.parameter
            .and_then(|p| symbol.params.get(p as usize))
            .map_or(&symbol.name, |p| &p.name)
    }
    pub fn owner_type(&self, id: SymbolId) -> Option<SymbolId> {
        self.unit(id.file)
            .enclosing_type(self.symbol(id).owner)
            .map(|index| SymbolId {
                file: id.file,
                local: index as u32,
            })
    }
    pub fn target(&self, file: u32, byte: u32) -> Result<Definition> {
        let unit = self.unit(file);
        unit.symbols
            .iter()
            .enumerate()
            .find_map(|(i, s)| {
                let symbol = SymbolId {
                    file,
                    local: i as u32,
                };
                if s.at.contains(byte as usize) {
                    return Some(Definition::from(symbol));
                }
                s.params
                    .iter()
                    .position(|p| p.at.contains(byte as usize))
                    .map(|p| Definition {
                        symbol,
                        parameter: Some(p as u32),
                    })
            })
            .context("No declaration at offset")
    }
}
