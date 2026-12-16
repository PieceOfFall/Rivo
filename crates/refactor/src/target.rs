use crate::{Rename, Session, Stop};
use anyhow::{Context, Result, ensure};
use rivo_core::Lines;
use rivo_java::{Definition, SymbolId};
use rivo_syntax::{Kind, Lang};
use serde_json::json;

impl Session<'_> {
    fn select_at(&mut self, path: &str, line: usize, column: usize) -> Result<Definition> {
        match self.resolver.at(path, line, column) {
            Err(err) if path.ends_with(".java") => {
                let db = self.resolver.db;
                if self.mappings.is_none() {
                    self.mappings = Some(rivo_framework::mapstruct::Mappings::collect(
                        db,
                        self.budget,
                    )?);
                }
                self.mappings
                    .as_ref()
                    .context("MapStruct index unavailable")?
                    .at(self.project, db, path, line, column)?
                    .ok_or(err)
            }
            other => other,
        }
    }
    pub(crate) fn select(&mut self, file: u32, q: &Rename) -> Result<Definition> {
        let db = self.resolver.db;
        let path = db.path(file);
        let unit = db.unit(file);
        let name = &q.symbol_name;
        ensure!(
            q.line.is_some() == q.column.is_some(),
            "line and column must be given together"
        );
        ensure!(
            !name.trim().is_empty() && !q.new_name.trim().is_empty(),
            "symbolName and newName must not be blank"
        );
        let mut choices = vec![];
        if let Some(snippet) = &q.context_snippet {
            if !snippet.contains(name.as_str()) {
                return Err(Stop::new("name_mismatch",format!("contextSnippet does not contain '{name}'. Pass a snippet that shows the symbol.")).into());
            }
            let text = db.files[file as usize].checked_text(self.project)?;
            let Some(at) = text.find(snippet) else {
                return Err(Stop::new(
                    "snippet_not_found",
                    "contextSnippet is not in this file. Read the file again and copy the snippet from its current text.",
                )
                .into());
            };
            // A repeated snippet can overlap itself. match_indices skips those hits.
            if text.rfind(snippet) != Some(at) {
                return Err(Stop::new(
                    "snippet_not_unique",
                    "contextSnippet matches this file more than once. Extend it until it is unique.",
                )
                .into());
            }
            let lines = Lines::new(&text);
            for (offset, _) in snippet.match_indices(name.as_str()) {
                self.budget.check()?;
                let p = lines.position(at + offset)?;
                if let Ok(d) = self.select_at(path, p.line, p.column)
                    && db.definition_name(d) == name
                    && !choices.contains(&d)
                {
                    choices.push(d);
                }
            }
        } else if let (Some(line), Some(column)) = (q.line, q.column) {
            let text = db.files[file as usize].checked_text(self.project)?;
            let pos = rivo_core::Position {
                line: line.try_into().unwrap_or_default(),
                column: column.try_into().unwrap_or_default(),
            };
            if Lines::new(&text).offset(pos).is_err() {
                return Err(Stop::new(
                    "position_out_of_bounds",
                    format!(
                        "Position {line}:{column} is outside this file. Both numbers are 1-based."
                    ),
                )
                .into());
            }
            let d = self.select_at(path, pos.line, pos.column).map_err(|_| {
                Stop::new(
                    "symbol_not_found",
                    format!("No symbol that can be renamed sits at {line}:{column}."),
                )
            })?;
            if db.definition_name(d) != name {
                return Err(Stop::new(
                    "name_mismatch",
                    format!(
                        "Position {line}:{column} resolves to '{}', not to '{name}'. Nothing was renamed.",
                        db.definition_name(d)
                    ),
                )
                .into());
            }
            choices.push(d);
        } else {
            for (local, s) in unit.symbols.iter().enumerate() {
                let symbol = SymbolId {
                    file,
                    local: local as u32,
                };
                if s.name == *name && s.kind != Kind::Constructor && !s.is_anonymous() {
                    choices.push(symbol.into());
                }
                for (index, p) in s.params.iter().enumerate() {
                    if p.name == *name
                        && !(unit.lang == Lang::Kotlin
                            && unit
                                .symbols
                                .iter()
                                .any(|v| v.at == p.at && v.kind == Kind::Field))
                    {
                        choices.push(Definition {
                            symbol,
                            parameter: Some(index as u32),
                        });
                    }
                }
            }
        }
        for target in &mut choices {
            if target.parameter.is_none() && db.symbol(target.symbol).kind == Kind::Constructor {
                *target = db
                    .owner_type(target.symbol)
                    .context("Constructor without a declaring class")?
                    .into();
            }
        }
        choices.sort_by_key(|d| (d.symbol.file, db.definition_span(*d).start));
        choices.dedup();
        if choices.is_empty() {
            return Err(Stop::new("symbol_not_found",format!("No symbol named '{name}' is declared in this file. Pass the file that declares it.")).into());
        }
        if let Some(index) = q.target_index {
            let count = choices.len();
            return usize::try_from(index).ok().and_then(|i| i.checked_sub(1)).and_then(|i| choices.get(i)).copied().ok_or_else(|| {
                Stop::new(
                    "target_index_out_of_range",
                    format!("targetIndex {index} is outside 1..{count}. This call reports {count} candidate(s). Send the same pathInProject, symbolName and contextSnippet as the call that listed them."),
                )
                .into()
            });
        }
        if let [d] = choices.as_slice() {
            return Ok(*d);
        }
        ensure!(
            choices.len() <= 512,
            "Use a context snippet to narrow down more than 512 candidates"
        );
        let mut items = vec![];
        for (index, d) in choices.iter().enumerate() {
            self.budget.check()?;
            let kind = if d.parameter.is_some() {
                "parameter".into()
            } else {
                format!("{:?}", db.symbol(d.symbol).kind).to_lowercase()
            };
            items.push(json!({"kind":kind,"targetIndex":index+1,"symbol":db.symbol_info(self.project,*d,0)?["symbolInfo"]}));
        }
        Err(Stop::new(
            "ambiguous_symbol",
            format!(
                "'{name}' matches {} symbols here. Nothing changed. Call again with every argument of this call plus targetIndex, or narrow the call with a contextSnippet that shows the one you mean.",
                items.len()
            ),
        )
        .with("candidates", items.into())
        .into())
    }
}

pub(crate) fn valid(name: &str, lang: Lang) -> bool {
    let mut chars = name.chars();
    let special = |ch: char| ch == '_' || (ch == '$' && lang == Lang::Java);
    let Some(first) = chars.next() else {
        return false;
    };
    if !(special(first) || unicode_ident::is_xid_start(first))
        || !chars.all(|ch| special(ch) || unicode_ident::is_xid_continue(ch))
        || name == "_"
        || name.len() > 1024
    {
        return false;
    }
    let keywords = match lang {
        Lang::Java => return !rivo_syntax::java_keyword(name),
        Lang::Kotlin => {
            "as break class continue do else false for fun if in interface is null object package return super this throw true try typealias typeof val var when while"
        }
    };
    !keywords.split_ascii_whitespace().any(|k| k == name)
}
