//! Resolve only project sources. A matching basename on its own is never
//! enough evidence for a JVM frame.
use rivo_java::{Snapshot, SymbolId};
use rivo_syntax::Lang;
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Location {
    pub file_path: String,
    pub line: usize,
    pub column: Option<usize>,
    pub symbol: Option<String>,
}

fn declaration(
    db: &Snapshot,
    file: u32,
    line: usize,
    column: Option<usize>,
    method: Option<&str>,
) -> Option<SymbolId> {
    let mut matches = Vec::new();
    for (n, s) in db.unit(file).symbols.iter().enumerate() {
        let range = &s.declaration;
        if line < range.start_line as usize || line > range.end_line as usize {
            continue;
        }
        if let Some(col) = column
            && ((line == range.start_line as usize && col < range.start_column as usize)
                || (line == range.end_line as usize && col > range.end_column as usize))
        {
            continue;
        }
        if let Some(name) = method {
            if !s.kind.callable() {
                continue;
            }
            let same = name == s.name
                || (name == "<init>" && s.kind == rivo_syntax::Kind::Constructor)
                || name
                    .strip_prefix("lambda$")
                    .and_then(|x| x.split_once('$'))
                    .is_some_and(|(m, _)| m == s.name)
                || name.strip_suffix("$default") == Some(&s.name);
            if !same {
                continue;
            }
        } else if s.kind == rivo_syntax::Kind::Local {
            continue;
        }
        matches.push(SymbolId {
            file,
            local: n as u32,
        });
    }
    matches.sort_unstable_by_key(|&id| db.symbol(id).extent.len());
    let id = *matches.first()?;
    if let Some(other) = matches.get(1) {
        let larger = &db.symbol(*other).extent;
        let inner = &db.symbol(id).extent;
        if larger.start > inner.start || larger.end < inner.end {
            return None;
        }
    }
    Some(id)
}

pub(super) fn compiler(
    db: &Snapshot,
    path: &str,
    line: usize,
    column: Option<usize>,
) -> Option<Location> {
    let file = db.file(path).ok()?;
    if line == 0 {
        return None;
    }
    Some(Location {
        file_path: path.to_owned(),
        line,
        column,
        symbol: declaration(db, file, line, column, None).map(|id| db.signature(id)),
    })
}

pub(super) fn frame(
    db: &Snapshot,
    class: &str,
    method: &str,
    source: &str,
    line: usize,
) -> Option<Location> {
    // Strip anonymous class ordinals, not the package, then match a single
    // indexed type and its declared source file.
    let name = class.split("$$Lambda$").next()?;
    let normalized = name
        .split('$')
        .take_while(|part| !part.starts_with(|c: char| c.is_ascii_digit()))
        .collect::<Vec<_>>()
        .join(".");
    let file = match db.types_named(&normalized) {
        [id] => id.file,
        [] if source.ends_with(".kt") => {
            let (pkg, local) = name.rsplit_once('.').unwrap_or(("", name));
            if local.strip_suffix("Kt")? != source.strip_suffix(".kt")? {
                return None;
            }
            let mut files = db.files.iter().enumerate().filter(|(_, f)| {
                f.unit.lang == Lang::Kotlin
                    && f.unit.package == pkg
                    && Path::new(&f.path).file_name().and_then(|s| s.to_str()) == Some(source)
            });
            let file = files.next()?.0 as u32;
            if files.next().is_some() {
                return None;
            }
            file
        }
        _ => return None,
    };
    if Path::new(db.path(file)).file_name()?.to_str()? != source {
        return None;
    }
    let id = declaration(db, file, line, None, Some(method))?;
    let sym = db.symbol(id);
    if let Some(owner) = db.owner_type(id) {
        if db.fqn(owner) != normalized {
            return None;
        }
    } else if db.unit(file).lang != Lang::Kotlin {
        return None;
    }
    Some(Location {
        file_path: db.path(file).to_owned(),
        line,
        column: (sym.at.line as usize == line).then_some(sym.at.column as usize),
        symbol: Some(db.signature(id)),
    })
}
