use super::Doc;
use crate::SymbolId;

impl Doc<'_> {
    pub(super) fn target(&self, id: SymbolId, token: &str) -> Option<String> {
        let name = self.resolver.type_name(id, token);
        if let [one] = self.db.types_named(&name) {
            return Some(self.db.fqn(*one));
        }
        if !token.chars().any(char::is_uppercase) {
            return None;
        }
        (self.library)(self.db.unit(id.file), &name)
    }

    pub(super) fn qualified(&self, id: SymbolId, raw: &str) -> String {
        let ty = raw.split('<').next().unwrap_or(raw).trim();
        let base = ty.trim_end_matches("[]").trim_end_matches("...");
        let suffix = ty[base.len()..].replace("...", "[]");
        if let Some(erased) = self.erase_type_param(id, base) {
            return format!("{erased}{suffix}");
        }
        let target = self.target(id, base).unwrap_or_else(|| base.to_owned());
        format!("{target}{suffix}")
    }

    pub(super) fn is_type_param_in_scope(&self, id: SymbolId, name: &str) -> bool {
        let mut cur = Some(id);
        while let Some(sym_id) = cur {
            let sym = self.db.symbol(sym_id);
            if sym.type_params.iter().any(|tp| tp == name) {
                return true;
            }
            cur = sym.owner.map(|local| SymbolId {
                file: sym_id.file,
                local,
            });
        }
        false
    }

    fn erase_type_param(&self, id: SymbolId, name: &str) -> Option<String> {
        let mut cur = Some(id);
        while let Some(sym_id) = cur {
            let sym = self.db.symbol(sym_id);
            if sym.type_params.iter().any(|tp| tp == name) {
                let unit = self.db.unit(sym_id.file);
                if let Some(bound) = unit
                    .upper_bounds(sym, name)
                    .find(|b| *b != "Object" && *b != "java.lang.Object")
                {
                    let base = bound.split('<').next().unwrap_or(bound).trim();
                    if base != name {
                        return Some(self.target(sym_id, base).unwrap_or_else(|| base.to_owned()));
                    }
                }
                return Some("java.lang.Object".to_owned());
            }
            cur = sym.owner.map(|local| SymbolId {
                file: sym_id.file,
                local,
            });
        }
        None
    }

    pub(super) fn link(&self, token: &str) -> String {
        let Some(fqn) = self.target(self.id, token) else {
            return token.to_owned();
        };
        let simple = token.rsplit('.').next().unwrap_or(token);
        let nested_rel = if let [one] = self.db.types_named(&fqn)
            && self.db.symbol(*one).owner.is_some()
        {
            let pkg = &self.db.unit(one.file).package;
            if pkg.is_empty() {
                Some(fqn.as_str())
            } else {
                fqn.strip_prefix(&format!("{pkg}."))
            }
        } else {
            None
        };
        let label = if let Some(rel) = nested_rel {
            rel
        } else if token.contains('.')
            && self.target(self.id, simple).as_deref() != Some(fqn.as_str())
        {
            fqn.as_str()
        } else {
            simple
        };
        crate::documentation::type_link(label, &fqn)
    }

    pub(super) fn ty(&self, raw: &str) -> String {
        crate::documentation::linked_type(raw, |part| self.link(part))
    }
}
