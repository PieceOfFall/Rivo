//! A call tree identifies constructors by the declaring class, unlike the
//! source index, which also retains the constructor's own declaration span.
mod enhanced;
mod presentation;
mod query;
mod type_text;
use super::{Resolver, types::split_generics};
use crate::{Snapshot, SymbolId};
use anyhow::{Result, bail};
pub use query::CallQuery;
use rivo_syntax::{Kind, Lang};

/// IDEA shortens the displayed argument list after seven parameters.
/// Keep full types available for resolution and for enhanced trees.
pub fn display_call_parameters(
    args: impl ExactSizeIterator<Item = String>,
    strict: bool,
) -> String {
    if strict && args.len() > 7 {
        let mut first = args.take(7).collect::<Vec<_>>();
        first.push("...".to_owned());
        first.join(", ")
    } else {
        args.collect::<Vec<_>>().join(", ")
    }
}

/// Display a JVM parameter in a call hierarchy. Java source FQNs remain
/// available to resolution even when the protocol shows only a short name.
pub fn display_type(ty: &str) -> String {
    let mut result = String::new();
    let mut start = 0;
    for (offset, c) in ty.char_indices() {
        if c == '_' || c == '$' || c == '.' || c.is_alphanumeric() {
            continue;
        }
        let token = &ty[start..offset];
        if let Some(base) = token.strip_suffix("...") {
            result.push_str(base.rsplit('.').next().unwrap_or(base));
            result.push_str("...");
        } else {
            result.push_str(token.rsplit('.').next().unwrap_or(token));
        }
        result.push(c);
        start = offset + c.len_utf8();
        if c == ',' && !ty[start..].starts_with(char::is_whitespace) {
            result.push(' ');
        }
    }
    let tail = &ty[start..];
    let (base, suffix) = tail
        .strip_suffix("...")
        .map_or((tail, ""), |base| (base, "..."));
    result.push_str(base.rsplit('.').next().unwrap_or(base));
    result.push_str(suffix);
    result
}

impl Snapshot {
    fn call_type(&self, id: SymbolId, ty: &str, strict: bool) -> String {
        if strict && self.unit(id.file).lang == Lang::Java {
            type_text::presentable_type(ty)
        } else {
            display_type(ty)
        }
    }

    /// No owner-qualified name can navigate into a method-local class
    /// or an anonymous implementation.
    pub(crate) fn has_callable_name(&self, id: SymbolId) -> bool {
        let unit = self.unit(id.file);
        let mut owner = self.symbol(id).owner;
        while let Some(parent) = owner {
            let enclosing = &unit.symbols[parent as usize];
            if !enclosing.kind.is_type() || unit.is_local_type(parent) {
                return false;
            }
            owner = enclosing.owner.filter(|&id| id < parent);
        }
        true
    }

    pub fn short_signature(&self, id: SymbolId) -> String {
        self.display_signature(id, false)
    }

    fn display_signature(&self, id: SymbolId, strict: bool) -> String {
        let s = self.symbol(id);
        let params = display_call_parameters(
            s.params.iter().map(|p| self.call_type(id, &p.ty, strict)),
            strict && self.unit(id.file).lang == Lang::Java,
        );
        format!("{}({params})", s.name)
    }

    pub fn call_signature(&self, id: SymbolId) -> String {
        self.tree_signature(id, false)
    }

    pub(crate) fn constructors(&self, ty: SymbolId) -> Vec<SymbolId> {
        let mut ids = self
            .unit(ty.file)
            .symbols
            .iter()
            .enumerate()
            .filter(|(_, item)| item.owner == Some(ty.local) && item.kind == Kind::Constructor)
            .map(|(local, _)| SymbolId {
                file: ty.file,
                local: local as u32,
            })
            .collect::<Vec<_>>();
        if ids.is_empty() {
            ids.push(ty);
        }
        ids
    }

    fn select_call_target(
        &self,
        query: &str,
        choices: &[SymbolId],
        strict: bool,
    ) -> Result<SymbolId> {
        self.select_with_labels(query, choices, |id| Ok(self.choice(id, strict)))
    }

    pub fn call_label(&self, id: SymbolId) -> String {
        self.choice(id, true)
    }

    fn select_with_labels(
        &self,
        query: &str,
        choices: &[SymbolId],
        mut describe: impl FnMut(SymbolId) -> Result<String>,
    ) -> Result<SymbolId> {
        match choices {
            [one] => Ok(*one),
            [] => no_callable(query),
            many => {
                const MAX_BYTES: usize = 1 << 20;
                let mut signatures = String::new();
                for &id in many.iter().take(crate::index::MAX_HITS) {
                    let item = describe(id)?;
                    if signatures.len() + item.len() + 1 > MAX_BYTES {
                        signatures.push_str("\n…");
                        break;
                    }
                    if !signatures.is_empty() {
                        signatures.push('\n');
                    }
                    signatures.push_str(&item);
                }
                bail!(
                    "Ambiguous symbolFqn \u{60}{query}\u{60}. Pass one exact signature as \u{60}symbolFqn\u{60}:\n{signatures}"
                )
            }
        }
    }

    fn choice(&self, id: SymbolId, strict: bool) -> String {
        let symbol = self.symbol(id);
        let params = display_call_parameters(
            symbol
                .params
                .iter()
                .map(|p| format!("{} {}", self.call_type(id, &p.ty, strict), p.name)),
            strict && self.unit(id.file).lang == Lang::Java,
        );
        let sig = self.tree_signature(id, strict);
        let (prefix, _) = sig.split_once('(').unwrap();
        let short = &sig[prefix.rfind('.').map_or(0, |n| n + 1)..];
        let returns = if symbol.ty.is_empty() {
            String::new()
        } else {
            format!(": {}", self.call_type(id, &symbol.ty, strict))
        };
        let owner = if symbol.kind.is_type() {
            Some(id)
        } else {
            self.owner_type(id)
        }
        .filter(|&owner| {
            !self.symbol(owner).is_anonymous() && !self.unit(owner.file).is_local_type(owner.local)
        })
        .map(|owner| {
            let kind = if matches!(self.symbol(owner).kind, Kind::Interface | Kind::Annotation) {
                "interface"
            } else {
                "class"
            };
            format!(" of {kind} {}", self.fqn(owner))
        })
        .unwrap_or_default();
        format!(
            "- {}({params}){returns}{owner} ({short})\n  symbolFqn: {sig}",
            symbol.name
        )
    }
}

fn no_callable<T>(query: &str) -> Result<T> {
    bail!(
        "No callable symbol found for symbolFqn \u{60}{query}\u{60}.\nPass a callable FQN such as \u{60}com.example.Service.run\u{60} or \u{60}com.example.Service.run(String)\u{60}.\nType roots are supported only when the language call hierarchy provider maps them to a callable target; use \u{60}search_symbol\u{60} to find callable symbols when needed."
    )
}
