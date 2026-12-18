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
        let ty = raw.split('<').next().unwrap_or(raw);
        let base = ty.trim_end_matches("[]").trim_end_matches("...");
        let suffix = ty[base.len()..].replace("...", "[]");
        let target = self.target(id, base).unwrap_or_else(|| base.to_owned());
        format!("{target}{suffix}")
    }

    pub(super) fn link(&self, token: &str) -> String {
        let Some(fqn) = self.target(self.id, token) else {
            return token.to_owned();
        };
        let simple = token.rsplit('.').next().unwrap_or(token);
        let label = if token.contains('.')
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
