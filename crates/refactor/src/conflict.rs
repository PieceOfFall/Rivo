use crate::{Session, Stop};
use anyhow::Result;
use rivo_java::{Definition, SymbolId};
use rivo_syntax::Kind;

impl Session<'_> {
    pub(crate) fn check_collision(&self, d: Definition, new: &str) -> Result<()> {
        let db = self.resolver.db;
        let id = d.symbol;
        let s = db.symbol(id);
        let path = db.path(id.file);
        if s.kind.is_type() && d.parameter.is_none() {
            let fqn = db.fqn(id);
            let name = format!("{}{new}", &fqn[..fqn.len() - s.name.len()]);
            if !db.types_named(&name).is_empty() {
                return Err(Stop::conflict(path, format!("Type {name} already exists.")).into());
            }
        }
        let local = d.parameter.is_some() || s.kind == Kind::Local;
        let owner = if d.parameter.is_some() {
            Some(id.local)
        } else {
            s.owner
        };
        if local
            && let Some(function) = owner
            && db.unit(id.file).symbols[function as usize]
                .params
                .iter()
                .any(|p| p.name == new)
        {
            return Err(Stop::conflict(path, format!("Parameter '{new}' already exists.")).into());
        }
        for (n, rhs) in db.unit(id.file).symbols.iter().enumerate() {
            if rhs.name != new || rhs.owner != owner {
                continue;
            }
            let dup = if local {
                rhs.kind == Kind::Local
                    && (d.parameter.is_some()
                        || (s.extent.start < rhs.extent.end && rhs.extent.start < s.extent.end))
            } else if s.kind == Kind::Method {
                rhs.kind == Kind::Method
                    && self.resolver.erased_parameters(id)
                        == self.resolver.erased_parameters(SymbolId {
                            file: id.file,
                            local: n as u32,
                        })
            } else if s.kind.is_type() {
                rhs.kind.is_type()
            } else {
                matches!(rhs.kind, Kind::Field | Kind::Constant)
            };
            if dup {
                let other = SymbolId {
                    file: id.file,
                    local: n as u32,
                };
                return Err(Stop::conflict(
                    path,
                    format!("{} is already declared here.", db.signature(other)),
                )
                .into());
            }
        }
        Ok(())
    }
}
