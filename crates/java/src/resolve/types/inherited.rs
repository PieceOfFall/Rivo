//! JLS 8.5 and 9.5. A member type is inherited under its declaring
//! identity. Walk each inheritance path only until a declaration hides
//! that name. Resolve the parent spelling without re-entering this walk.
use super::{Lookup, Resolver};
use crate::SymbolId;
use rivo_syntax::Kind;
use std::collections::HashSet;

const MAX_BASES: usize = 64;

impl Resolver<'_> {
    /// Resolve the first class and then walk its members, so Sub.Token.View
    /// can use a Token declared by Base, regardless of package spelling.
    pub(super) fn qualified_member(
        &self,
        file: u32,
        owner: Option<u32>,
        name: &str,
    ) -> Lookup<Option<String>> {
        if name.len() > 8192 || name.matches('.').take(33).count() > 32 {
            return Ok(None);
        }
        let db = self.db;
        for (index, _) in name.match_indices('.') {
            let base = &name[..index];
            let expanded = if !base.contains('.') && base.starts_with(char::is_uppercase) {
                self.qualify_in(file, owner, base, true)?
            } else {
                None
            };
            let mut current = match db.types_named(expanded.as_deref().unwrap_or(base)) {
                [] => continue,
                [id] => *id,
                many => return Err(many.to_vec()),
            };
            for part in name[index + 1..].split('.') {
                let key = format!("{}.{part}", db.fqn(current));
                match db.types_named(&key) {
                    [id] => current = *id,
                    [] => {
                        if db.symbol(current).parents.is_empty() {
                            return Ok(None);
                        }
                        let Some(found) = self.inherited_type(current, part)? else {
                            return Ok(None);
                        };
                        current = found;
                    }
                    many => return Err(many.to_vec()),
                }
            }
            return Ok(Some(db.fqn(current)));
        }
        Ok(None)
    }

    pub(super) fn inherited_type(&self, class: SymbolId, prefix: &str) -> Lookup<Option<SymbolId>> {
        let db = self.db;
        if !db.named(prefix).iter().any(|&id| {
            let s = db.symbol(id);
            s.kind.is_type() && s.owner.is_some() && !db.unit(id.file).is_local_type(id.local)
        }) {
            return Ok(None);
        }
        let package = &db.unit(class.file).package;
        let mut stack = vec![(class, true)];
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        while let Some((current, same_package)) = stack.pop() {
            if !seen.insert((current, same_package)) {
                continue;
            }
            if seen.len() > MAX_BASES {
                return Ok(None);
            }
            let ty = db.symbol(current);
            if current != class {
                let name = format!("{}.{prefix}", db.fqn(current));
                match db.types_named(&name) {
                    [] => {}
                    [id] => {
                        let decl = db.symbol(*id);
                        if !decl.has_flag("private")
                            && (same_package
                                || decl.has_flag("public")
                                || decl.has_flag("protected")
                                || matches!(ty.kind, Kind::Interface | Kind::Annotation))
                        {
                            found.push(*id);
                        }
                        continue;
                    }
                    many => return Err(many.to_vec()),
                }
            }
            for parent in &ty.parents {
                let erased = super::erase_arguments(parent);
                let base = erased.trim();
                let qualified = self.qualify_in(current.file, ty.owner, base, false)?;
                if let [id] = db.types_named(qualified.as_deref().unwrap_or(base)) {
                    let accessible = same_package && &db.unit(id.file).package == package;
                    stack.push((*id, accessible));
                    if stack.len() > MAX_BASES {
                        return Ok(None);
                    }
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        match found.as_slice() {
            [] => Ok(None),
            [id] => Ok(Some(*id)),
            _ => Err(found),
        }
    }
}
