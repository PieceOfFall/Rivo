//! Java type spellings used by the two name providers. These are the
//! declared types, before capture, erasure, or varargs conversion.
use super::{Resolver, SymbolId};

impl Resolver<'_> {
    fn qualify_component(&self, context: SymbolId, word: &str, result: &mut String) {
        if word.starts_with(char::is_lowercase) {
            result.push_str(word);
            return;
        }
        let mut current = Some(context);
        while let Some(id) = current {
            let symbol = self.db.symbol(id);
            if symbol.type_params.iter().any(|p| p == word) {
                result.push_str(word);
                return;
            }
            current = symbol
                .owner
                .filter(|&i| i < id.local)
                .map(|local| SymbolId { local, ..id });
        }
        let name = self.type_name(context, word);
        if !name.contains('.') && rivo_java_se::is_platform_type(&format!("java.lang.{name}")) {
            result.push_str("java.lang.");
        }
        result.push_str(&name);
    }

    /// Render a declared type as in PsiType.getCanonicalText(false), before
    /// substituting method arguments, capture, erasure or varargs conversion.
    pub fn canonical_type(&self, context: SymbolId, source: &str) -> String {
        render(source, Some((self, context)))
    }
}

pub(super) fn presentable_type(source: &str) -> String {
    render(source, None)
}

fn render(source: &str, canonical: Option<(&Resolver<'_>, SymbolId)>) -> String {
    let mut rest = source.trim();
    let mut result = String::with_capacity(rest.len());
    let mut start = 0;
    let mut enclosing = Vec::new();
    // PsiNameHelper displays only the last reference, including its own
    // type arguments. A canonical name keeps parameterized qualifiers.
    while !rest.is_empty() {
        if let Some(tail) = rest.strip_prefix("...") {
            result.push_str("...");
            rest = tail.trim_start();
            continue;
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || ".,<>[]?&".contains(c))
            .unwrap_or(rest.len());
        if end > 0 {
            let name = &rest[..end];
            if matches!(name, "extends" | "super") {
                result.push(' ');
                result.push_str(name);
                result.push(' ');
                start = result.len();
            } else if let Some((resolver, id)) = canonical
                && start == result.len()
            {
                resolver.qualify_component(id, name, &mut result);
            } else {
                result.push_str(name);
            }
            rest = rest[end..].trim_start();
            continue;
        }
        let token = rest.as_bytes()[0] as char;
        rest = rest[1..].trim_start();
        match token {
            '.' if canonical.is_none() => result.truncate(start),
            '<' => {
                result.push(token);
                enclosing.push(start);
                start = result.len();
            }
            '>' => {
                result.push(token);
                start = enclosing.pop().unwrap_or_default();
            }
            ',' | '&' => {
                result.push_str(match token {
                    '&' => " & ",
                    _ if canonical.is_some() => ",",
                    _ => ", ",
                });
                start = result.len();
            }
            _ => result.push(token),
        }
    }
    result
}
