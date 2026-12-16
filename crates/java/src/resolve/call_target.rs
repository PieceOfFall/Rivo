//! A call tree identifies constructors by the declaring class, unlike the
//! source index, which also retains the constructor's own declaration span.
mod presentation;
mod query;
use super::{Resolver, types::split_generics};
use crate::{Snapshot, SymbolId};
use anyhow::{Result, bail, ensure};
pub use query::CallQuery;
use rivo_syntax::{Kind, Lang};

fn compact(s: &str) -> String {
    s.split_whitespace()
        .collect::<String>()
        .replace('$', ".")
        .replace("...", "[]")
}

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
            s.params.iter().map(|p| display_type(&p.ty)),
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

    /// Accept a class root only when it maps to an actual or implicit
    /// constructor. Never dispatch from a field or a bare interface name.
    pub fn call_target(&self, query: &str, idea_compat: bool) -> Result<SymbolId> {
        self.select_call_target(query, &self.exact_targets(query, idea_compat)?, idea_compat)
    }

    fn exact_targets(&self, query: &str, idea_compat: bool) -> Result<Vec<SymbolId>> {
        ensure!(query.len() <= 8192, "Callable name is too long");
        let q = compact(query);
        let (name, params) = if let Some((head, tail)) = q.split_once('(') {
            let Some(args) = tail.strip_suffix(')') else {
                return Ok(vec![]);
            };
            (head, Some(split_generics(args)))
        } else {
            (q.as_str(), None)
        };
        let simple = name.rsplit('.').next().unwrap_or(name);
        let suffix = format!(".{name}");
        let mut choices = Vec::new();
        for &id in self.named(simple) {
            let fqn = self.fqn(id);
            if fqn != name && !fqn.ends_with(&suffix) {
                continue;
            }
            match self.symbol(id).kind {
                Kind::Class | Kind::Record | Kind::Enum => {
                    let ctors = self.constructors(id);
                    // The Java provider maps implicit constructors from
                    // their type. Explicit constructors are members. An
                    // enclosing class can also resolve a nested signature.
                    if !idea_compat
                        || self.unit(id.file).lang != Lang::Java
                        || ctors == [id]
                        || (params.is_some()
                            && (self.symbol(id).owner.is_some()
                                || self
                                    .path(id.file)
                                    .rsplit('/')
                                    .next()
                                    .is_some_and(|s| s.contains('$') && s.ends_with(".class"))))
                    {
                        choices.extend(ctors);
                    }
                }
                Kind::Method | Kind::Constructor => choices.push(id),
                _ => {}
            }
        }
        if choices.is_empty()
            && idea_compat
            && let Some((owner, method)) = name.rsplit_once('.')
        {
            for &ty in self.types_named(owner) {
                if method == self.symbol(ty).name
                    && params.is_none()
                    && self.constructors(ty) == [ty]
                    && self.symbol(ty).kind == Kind::Class
                {
                    choices.push(ty);
                }
                for (n, member) in self.unit(ty.file).symbols.iter().enumerate() {
                    if member.owner == Some(ty.local)
                        && member.kind == Kind::Method
                        && member.name.eq_ignore_ascii_case(method)
                    {
                        choices.push(SymbolId {
                            file: ty.file,
                            local: n as u32,
                        });
                    }
                }
            }
        }
        if idea_compat
            && params.is_none()
            && let Some(&first) = choices.first()
            && self.symbol(first).kind == Kind::Constructor
            && choices
                .iter()
                .all(|&id| self.owner_type(id) == self.owner_type(first))
        {
            return Ok(vec![first]);
        }
        if let Some(args) = params {
            let r = Resolver::new(self);
            let matching = choices
                .iter()
                .copied()
                .filter(|id| {
                    let sym = self.symbol(*id);
                    args.len() == sym.params.len()
                        && args.iter().zip(&sym.params).all(|(provided, actual)| {
                            if idea_compat && sym.kind == Kind::Constructor && choices.len() > 1 {
                                let target =
                                    r.ty(id.file, sym.owner, &actual.ty, &Default::default());
                                let mut canonical = compact(&target.display());
                                if !target.name.contains('.')
                                    && rivo_java_se::is_platform_type(&format!(
                                        "java.lang.{}",
                                        target.name
                                    ))
                                {
                                    canonical.insert_str(0, "java.lang.");
                                }
                                return *provided == canonical;
                            }
                            if *provided == compact(&actual.ty)
                                || *provided == compact(&display_type(&actual.ty))
                            {
                                return true;
                            }
                            let actual = r.ty(id.file, sym.owner, &actual.ty, &Default::default());
                            if provided.starts_with("java.lang.")
                                && actual.name.contains('.')
                                && !actual.name.starts_with("java.lang.")
                            {
                                return false;
                            }
                            let provided = r.ty(id.file, sym.owner, provided, &Default::default());
                            actual == provided
                        })
                })
                .collect::<Vec<_>>();
            if !matching.is_empty() || !idea_compat {
                choices = matching;
            }
        }
        Ok(choices)
    }

    fn select_call_target(
        &self,
        query: &str,
        choices: &[SymbolId],
        strict: bool,
    ) -> Result<SymbolId> {
        match choices {
            [one] => Ok(*one),
            [] => no_callable(query),
            many => {
                const MAX_BYTES: usize = 1 << 20;
                let mut signatures = String::new();
                for &id in many.iter().take(crate::index::MAX_HITS) {
                    let item = self.choice(id, strict);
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
                .map(|p| format!("{} {}", display_type(&p.ty), p.name)),
            strict && self.unit(id.file).lang == Lang::Java,
        );
        let sig = self.tree_signature(id, strict);
        let (prefix, _) = sig.split_once('(').unwrap();
        let short = &sig[prefix.rfind('.').map_or(0, |n| n + 1)..];
        let returns = if symbol.ty.is_empty() {
            String::new()
        } else {
            format!(": {}", display_type(&symbol.ty))
        };
        let owner = if symbol.kind.is_type() {
            Some(id)
        } else {
            self.owner_type(id)
        }
        .filter(|&owner| !self.symbol(owner).is_anonymous())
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
