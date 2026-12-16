//! Name resolution for an SDK source file and its Javadoc references.
use super::Doc;
use rivo_java::documentation::{NBSP, external, type_link};
use rivo_java_se::{annotations, is_platform_type};
use rivo_syntax::Symbol;

impl Doc<'_> {
    pub(super) fn resolve(&self, raw: &str) -> Option<String> {
        if raw.is_empty() || raw.len() > 2048 {
            return None;
        }
        if is_platform_type(raw) && raw.contains('.') {
            return Some(raw.into());
        }
        let unit = &self.file.unit;
        let first = raw.split('.').next()?;
        if !first.starts_with(char::is_uppercase) {
            return None;
        }
        if let Some(import) = unit
            .imports
            .iter()
            .find(|i| i.path.rsplit('.').next() == Some(first))
        {
            let name = format!("{}{}", import.path, &raw[first.len()..]);
            if is_platform_type(&name) {
                return Some(name);
            }
        }
        for owner in [
            self.target.owner.as_str(),
            self.target.top_level(),
            unit.package.as_str(),
            "java.lang",
        ] {
            let name = format!("{owner}.{raw}");
            if is_platform_type(&name) {
                return Some(name);
            }
        }
        for import in &unit.imports {
            if let Some(package) = import.path.strip_suffix(".*") {
                let name = format!("{package}.{raw}");
                if is_platform_type(&name) {
                    return Some(name);
                }
            }
        }
        None
    }

    pub(super) fn qualified(&self, raw: &str) -> String {
        let erased = crate::source_signature::erase(raw);
        let name = erased.trim_end_matches("[]");
        if let Some(base) = self.resolve(name) {
            return base + &erased[name.len()..];
        }
        for scope in [self.symbol(), self.class()] {
            if scope.type_params.iter().any(|p| p == name) {
                let bound = self
                    .file
                    .unit
                    .first_bound(scope, name)
                    .unwrap_or("java.lang.Object");
                let fqn = self
                    .resolve(bound.split('<').next().unwrap_or(bound))
                    .unwrap_or_else(|| bound.to_owned());
                return fqn + &erased[name.len()..];
            }
        }
        erased
    }

    fn token(&self, text: &str) -> String {
        let raw = text.trim_end_matches("...");
        if self
            .class()
            .type_params
            .iter()
            .chain(&self.symbol().type_params)
            .any(|n| n == raw)
        {
            return text.to_owned();
        }
        let Some(fqn) = self.resolve(raw) else {
            return text.to_owned();
        };
        let label = if fqn == self.target.owner
            || fqn.starts_with("java.lang.") && !fqn[10..].contains('.')
        {
            fqn.rsplit('.').next().unwrap_or(&fqn)
        } else {
            &fqn
        };
        type_link(label, &fqn) + &text[raw.len()..]
    }

    pub(super) fn ty(&self, raw: &str) -> String {
        rivo_java::documentation::linked_type(raw, |part| self.token(part))
    }

    pub(super) fn variables(&self, s: &Symbol) -> String {
        if s.type_params.is_empty() {
            return String::new();
        }
        let vars = s
            .type_params
            .iter()
            .map(|name| {
                let mut text = String::new();
                let key = format!("{}#<{name}>", self.target.owner);
                if s.kind.is_type() {
                    for a in annotations::lookup(&key) {
                        text += &external(a.name);
                        text.push(NBSP);
                    }
                }
                text += name;
                let bounds = self
                    .file
                    .unit
                    .upper_bounds(s, name)
                    .map(|t| self.ty(t))
                    .collect::<Vec<_>>();
                if !bounds.is_empty() {
                    text += " extends ";
                    text += &bounds.join(" & ");
                }
                text
            })
            .collect::<Vec<_>>();
        format!("<{}>", vars.join(", "))
    }
}
