//! JVM launch entry points shared by execution and static inspections.
use crate::{Kind, Lang, Symbol};

pub fn is_main(s: &Symbol, lang: Lang, java_level: Option<u16>) -> bool {
    if s.kind != Kind::Method || s.name != "main" || s.has_flag("private") {
        return false;
    }
    if lang == Lang::Java && s.ty != "void" {
        return false;
    }
    // Unnamed classes and instance main methods are standard as of Java 25.
    // Older launchers require the public static entry point and String[].
    if lang == Lang::Java
        && java_level.is_some_and(|v| v < 25)
        && (!s.has_flag("static") || !s.has_flag("public") || s.params.is_empty())
    {
        return false;
    }
    match s.params.as_slice() {
        [] => true,
        [p] => matches!(
            p.ty.replace(' ', "").as_str(),
            "String[]"
                | "String..."
                | "java.lang.String[]"
                | "java.lang.String..."
                | "Array<String>"
        ),
        _ => false,
    }
}
