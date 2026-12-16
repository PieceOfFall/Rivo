// java.beans.Introspector.decapitalize preserves names such as URLReader.
pub(crate) fn decapitalize(name: &str) -> String {
    let mut letters = name.chars();
    let Some(first) = letters.next() else {
        return String::new();
    };
    if first.is_uppercase() && letters.clone().next().is_some_and(char::is_uppercase) {
        return name.to_owned();
    }
    first.to_lowercase().chain(letters).collect()
}

/// JavaBeans read method. Preserve acronyms as java.beans.Introspector does.
pub(crate) fn property(s: &rivo_syntax::Symbol) -> Option<String> {
    if s.kind != rivo_syntax::Kind::Method
        || !s.params.is_empty()
        || matches!(s.ty.as_str(), "" | "void" | "Unit")
        || s.has_flag("private")
        || s.has_flag("static")
    {
        return None;
    }
    let name = s.name.strip_prefix("get").or_else(|| {
        if matches!(s.ty.as_str(), "boolean" | "Boolean") {
            s.name.strip_prefix("is")
        } else {
            None
        }
    })?;
    (!name.is_empty()).then(|| decapitalize(name))
}
