use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_inspect::unnecessary_imports;
use rivo_syntax::{Lang, parse};
use std::collections::HashSet;

/// Only rewrite complete import lines. Keep comments and inline imports
/// untouched when reordering them would implicitly move other source text.
pub(super) fn optimize(lang: Lang, src: &str, idea: bool, budget: &Budget) -> Result<String> {
    let unit = parse(lang, src, budget)?;
    ensure!(
        unit.diagnostics.is_empty(),
        "Fix syntax errors before optimizing imports"
    );
    if unit.imports.is_empty() {
        return Ok(src.into());
    }
    let unused: HashSet<_> = unnecessary_imports(&unit, src)
        .into_iter()
        .map(|(i, _)| i)
        .collect();
    let mut rows = vec![];
    let mut first = src.len();
    let mut last = 0;
    for (index, import) in unit.imports.iter().enumerate() {
        let pos = import.at.start as usize;
        let start = src[..pos].rfind('\n').map_or(0, |p| p + 1);
        let end = src[pos..].find('\n').map_or(src.len(), |p| pos + p + 1);
        if start < last || (last > 0 && !src[last..start].trim().is_empty()) {
            return Ok(src.into());
        }
        let row = src[start..end].trim();
        if !row.starts_with("import ")
            || row.contains("//")
            || row.contains("/*")
            || (lang == Lang::Java && (!row.ends_with(';') || row.matches(';').count() != 1))
        {
            return Ok(src.into());
        }
        first = first.min(start);
        last = end;
        if !unused.contains(&index) {
            rows.push((import.is_static, import.path.as_str(), row));
        }
    }
    let java_change = idea && lang == Lang::Java;
    if java_change && unused.is_empty() && rows.is_sorted() {
        return Ok(src.to_owned());
    }
    rows.sort_unstable();
    let eol = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = String::from(&src[..first]);
    if java_change && !out.is_empty() && !out.ends_with(&format!("{eol}{eol}")) {
        out.push_str(eol);
    }
    for (i, (is_static, _, row)) in rows.iter().enumerate() {
        if i > 0 && *is_static != rows[i - 1].0 {
            out.push_str(eol);
        }
        out.push_str(row);
        out.push_str(eol);
    }
    if rows.is_empty() && src[last..].starts_with(eol) {
        last += eol.len();
    } else if java_change && !rows.is_empty() && last < src.len() && !src[last..].starts_with(eol) {
        out.push_str(eol);
    }
    out.push_str(&src[last..]);
    let next = parse(lang, &out, budget)?;
    ensure!(
        next.diagnostics.is_empty()
            && next.symbols.len() == unit.symbols.len()
            && next.refs.len() == unit.refs.len(),
        "Import edit changed the source structure"
    );
    Ok(out)
}
