//! Compare an erased classfile signature with names as written in a
//! source attachment using its enclosing declarations, package and imports.
mod mirror;
mod navigation;
pub(crate) use mirror::Mirror;
pub(crate) use navigation::Signatures;
use rivo_syntax::Unit;

pub(crate) fn erase(ty: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for c in ty.chars() {
        match c {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            _ if depth == 0 && !c.is_whitespace() => out.push(c),
            _ => {}
        }
    }
    out.replace("...", "[]")
}

pub(crate) fn matching(unit: &Unit, ty: &str, expected: &str) -> bool {
    let ty = erase(ty);
    if ty == expected {
        return true;
    }
    let base = ty.trim_end_matches("[]");
    let Some((pkg, _)) = expected.rsplit_once('.') else {
        return false;
    };
    if !expected.ends_with(&format!(".{ty}")) {
        return false;
    }
    pkg == unit.package
        || pkg == "java.lang"
        || unit
            .imports
            .iter()
            .any(|imp| imp.path == format!("{pkg}.{base}") || imp.path == format!("{pkg}.*"))
}
