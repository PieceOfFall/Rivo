//! A dotted expression can start with a package as well as with a value.
//! Only unresolved identifier prefixes can form packages. Never reinterpret
//! a local, field, call result or array element as part of a qualified type.
use super::{Resolved, Resolver, Ty};
use crate::{RefId, Snapshot};
use rivo_syntax::{Expr, UseKind};

impl Resolver<'_> {
    // Resolve the plain parent spelling without re-entering type lookup.
    // Implicitly inherited member types include JavaFileManager.Location.
    pub(super) fn inherited_platform_type(
        &self,
        file: u32,
        parents: &[String],
        short: &str,
    ) -> Option<String> {
        let owners = rivo_java_se::member_type_owners(short);
        if owners.is_empty() {
            return None;
        }
        let unit = self.db.unit(file);
        let mut result = None;
        let release = self.db.release(file);
        for raw in parents {
            let name = raw.split('<').next()?.trim();
            let parent = if name.starts_with("java.") || name.starts_with("javax.") {
                name
            } else if let Some(import) = unit
                .imports
                .iter()
                .find(|i| i.path.rsplit('.').next() == Some(name))
            {
                &import.path
            } else {
                name
            };
            for owner in owners {
                if rivo_java_se::reference_assignable(parent, owner, release) != Some(true) {
                    continue;
                }
                let member = format!("{owner}.{short}");
                if rivo_java_se::reference_assignable(&member, &member, release) != Some(true) {
                    continue;
                }
                if result.as_ref().is_some_and(|r| r != &member) {
                    return None;
                }
                result = Some(member);
            }
        }
        result
    }

    pub(super) fn qualified_type(&self, id: RefId) -> Option<Resolved> {
        let db = self.db;
        let name = db.dotted_value_if(id, |segment| {
            // Receiver lookup happens before this fallback. A bound value
            // must never be reinterpreted as a package name.
            self.memo.get(&segment).is_some_and(|prefix| {
                prefix.def.is_none() && prefix.ambiguous.is_empty() && prefix.ty.unknown()
            })
        })?;
        match db.types_named(&name) {
            [declaration] => Some(Resolved::bound(*declaration, Ty::named(name))),
            [] if rivo_java_se::is_platform_type(&name) => Some(Resolved::inferred(Ty::named(
                super::types::implicit_java_name(&name),
            ))),
            [] => None,
            ambiguous => Some(Resolved {
                ambiguous: ambiguous.to_vec(),
                ..Resolved::default()
            }),
        }
    }
}

impl Snapshot {
    /// Lexical identifier chain, for finding possible type declarations
    /// before name binding. A match alone does not establish a type.
    pub fn dotted_value(&self, id: RefId) -> Option<String> {
        self.dotted_value_if(id, |_| true)
    }

    fn dotted_value_if(&self, id: RefId, allowed: impl Fn(RefId) -> bool) -> Option<String> {
        let mut segment = id;
        let mut parts = Vec::new();
        let mut bytes = 0usize;
        loop {
            let r = self.reference(segment);
            bytes += r.name.len() + 1;
            if r.kind != UseKind::Value || parts.len() >= 32 || bytes > 4096 {
                return None;
            }
            parts.push(r.name.as_str());
            match r.receiver {
                Expr::Unqualified => break,
                Expr::Ref(start) if start < r.at.start => {
                    segment = self.reference_at(id.file, start)?;
                    if !allowed(segment) {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        if parts.len() < 2 {
            return None;
        }
        parts.reverse();
        Some(parts.join("."))
    }
}
