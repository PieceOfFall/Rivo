use crate::{Plan, Session, Stop};
use anyhow::{Context, Result, ensure};
use rivo_core::Change;
use rivo_java::{RefId, Resolver};
use serde_json::json;
use std::{collections::BTreeMap, ops::Range};

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Unit(u32),
    Mapper,
    Launcher,
}
pub(crate) struct FileEdits {
    before: String,
    symbols: BTreeMap<usize, Substitution>,
    file: Source,
}
struct Substitution {
    end: usize,
    text: String,
    usage: bool,
}

impl FileEdits {
    pub(crate) fn new(before: String, file: Source) -> Self {
        Self {
            before,
            symbols: BTreeMap::new(),
            file,
        }
    }
    pub(crate) fn replace(
        &mut self,
        range: Range<usize>,
        old: &str,
        new: &str,
        usage: bool,
    ) -> Result<()> {
        let actual = self
            .before
            .get(range.clone())
            .context("Edit outside source text")?;
        let text = if actual == old {
            new.to_owned()
        } else if actual.starts_with('\u{60}')
            && actual.ends_with('\u{60}')
            && actual.trim_matches('\u{60}') == old
        {
            format!("\u{60}{new}\u{60}")
        } else {
            anyhow::bail!("Cannot verify original identifier '{old}'");
        };
        if let Some(prev) = self.symbols.get(&range.start) {
            ensure!(
                prev.end == range.end && prev.text == text,
                "Overlapping changes"
            );
            return Ok(());
        }
        self.symbols.insert(
            range.start,
            Substitution {
                end: range.end,
                text,
                usage,
            },
        );
        Ok(())
    }
    fn render(&self) -> Result<String> {
        let mut out = String::with_capacity(self.before.len());
        let mut cursor = 0;
        for (&start, edit) in &self.symbols {
            ensure!(cursor <= start, "Overlapping changes");
            out.push_str(&self.before[cursor..start]);
            out.push_str(&edit.text);
            cursor = edit.end;
        }
        out.push_str(&self.before[cursor..]);
        Ok(out)
    }
}

impl Session<'_> {
    pub(crate) fn edit(
        &mut self,
        file: u32,
        range: Range<usize>,
        old: &str,
        new: &str,
        usage: bool,
    ) -> Result<()> {
        self.budget.check()?;
        let db = self.resolver.db;
        let path = db.path(file);
        if !self.edits.contains_key(path) {
            let source = db.files[file as usize].checked_text(self.project)?;
            self.edits
                .insert(path.to_string(), FileEdits::new(source, Source::Unit(file)));
        }
        let edits = self.edits.get_mut(path).context("Missing edit set")?;
        // The index uses decoded Java names. Verify the token from the
        // checked source snapshot and replace its entire original byte span.
        if db.unit(file).lang == rivo_syntax::Lang::Java
            && let Some(raw) = edits.before.get(range.clone())
            && raw.contains("\\u")
            && rivo_syntax::java_identifier(raw) == old
        {
            let expected = raw.to_owned();
            return edits.replace(range, &expected, new, usage);
        }
        edits.replace(range, old, new, usage)
    }

    pub(crate) fn finish(&mut self) -> Result<Plan> {
        let db = self.resolver.db;
        let mut next = BTreeMap::new();
        let mut total = 0;
        for (path, edits) in &self.edits {
            self.budget.check()?;
            let text = edits.render()?;
            total += text.len() + edits.before.len();
            ensure!(total <= 128 * 1024 * 1024, "Edit batch exceeds 128 MiB");
            next.insert(path.to_string(), text);
        }
        let overlay = db.overlay(
            self.edits.iter().filter_map(|(path, e)| match e.file {
                Source::Unit(id) => Some((id, next[path].as_str())),
                _ => None,
            }),
            self.budget,
        )?;
        self.verify_mapstruct(&overlay)?;
        let mut after = Resolver::new(&overlay);
        let mut changes = vec![];
        let mut usages = self.dispatch_uses;
        let files = self.edits.len();
        for (path, edits) in std::mem::take(&mut self.edits) {
            self.budget.check()?;
            if let Source::Unit(file) = edits.file {
                let a = db.unit(file);
                let b = overlay.unit(file);
                if !a.diagnostics.is_empty()
                    || !b.diagnostics.is_empty()
                    || a.refs.len() != b.refs.len()
                    || a.symbols.len() != b.symbols.len()
                    || a.symbols.iter().zip(&b.symbols).any(|(a, b)| {
                        a.kind != b.kind || a.owner != b.owner || a.params.len() != b.params.len()
                    })
                {
                    return Err(Stop::conflict(&path,"Cannot verify the edited syntax tree. Check for syntax errors or contextual keywords.").into());
                }
                for (i, (old, new)) in a.refs.iter().zip(&b.refs).enumerate() {
                    if i % 128 == 0 {
                        self.budget.check()?;
                    }
                    let id = RefId {
                        file,
                        local: i as u32,
                    };
                    let before_target = self.resolver.definition(id);
                    let after_target = after.definition(id);
                    if before_target != after_target
                        || (old.name != new.name && after_target.is_none())
                    {
                        return Err(Stop::conflict(
                            &path,
                            format!(
                                "Reference '{}' at {}:{} would resolve to a different declaration.",
                                old.name, old.at.line, old.at.column
                            ),
                        )
                        .into());
                    }
                }
            } else if matches!(edits.file, Source::Launcher) {
                rivo_run::validate_xml(&next[&path])?;
            } else {
                rivo_framework::mybatis::Mapper::parse(&next[&path], self.budget)?
                    .context("Invalid mapper after edits")?;
            }
            usages += edits.symbols.values().filter(|s| s.usage).count();
            let text = next.remove(&path).context("Missing output text")?;
            let destination = if let Some(to) = self.move_to.get(&path) {
                changes.push(Change {
                    path: path.into(),
                    before: Some(edits.before),
                    after: None,
                });
                (to.clone(), None)
            } else {
                (path, Some(edits.before))
            };
            changes.push(Change {
                path: destination.0.into(),
                before: destination.1,
                after: Some(text),
            });
        }
        let result = json!({"ok":true,"applied":false,"resolvedSymbol":self.resolved,"affects":{"files":files,"usages":usages}});
        Ok(Plan {
            result,
            changes,
            moved: std::mem::take(&mut self.move_to),
        })
    }
}
