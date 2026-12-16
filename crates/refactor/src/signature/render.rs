//! Rebuild complete list interiors. Recurse into retained source fragments so an
//! inner call remains attached to its original argument. Preserve a source map
//! for all copied tokens to verify their bindings in the reparsed snapshot.
use super::{Analysis, Layout, lists::List, parameters::Slot, sites::Site};
use crate::Stop;
use anyhow::{Result, ensure};
use rivo_core::{Budget, MAX_FILE_BYTES};
use rivo_syntax::{Lang, syntax_tree};
use std::{collections::BTreeMap, ops::Range};

pub(super) struct Edit {
    pub before: String,
    pub after: String,
    copied: BTreeMap<usize, (usize, usize)>,
}
impl Edit {
    pub fn offset(&self, old: u32) -> Option<u32> {
        let old = old as usize;
        let (&start, &(end, to)) = self.copied.range(..=old).next_back()?;
        (old < end).then(|| (to + (old - start)) as u32)
    }

    fn copy(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        self.copied
            .insert(range.start, (range.end, self.after.len()));
        self.after.push_str(&self.before[range]);
    }
}

impl Analysis<'_> {
    pub fn rewrite(&mut self, file: u32, source: String, sites: &[Site]) -> Result<Edit> {
        let db = self.resolver.db;
        let tree = syntax_tree(db.unit(file).lang, &source, self.budget)?;
        if tree.root_node().has_error() || !db.unit(file).diagnostics.is_empty() {
            return Err(Stop::new(
                "syntax_error",
                format!("Fix syntax errors in {} first.", db.path(file)),
            )
            .into());
        }
        let mut operations = BTreeMap::new();
        for site in sites {
            self.budget.check()?;
            if site.declaration
                && let Some((range, text)) = self.javadoc(&source, tree.root_node(), site)?
            {
                operations.insert(range.start, Operation::Documentation { range, text });
            }
            let list = self.list(file, &source, tree.root_node(), site)?;
            ensure!(
                operations
                    .insert(list.range.start - 1, Operation::Parameters(list))
                    .is_none(),
                "Duplicate source edit"
            );
        }
        let output = String::with_capacity(source.len());
        let mut edit = Edit {
            before: source,
            after: output,
            copied: BTreeMap::new(),
        };
        let renderer = Renderer {
            lang: db.unit(file).lang,
            layout: &self.layout,
            budget: self.budget,
            operations,
        };
        let end = edit.before.len();
        renderer.region(&mut edit, 0..end, 0)?;
        ensure!(
            edit.after.len() as u64 <= MAX_FILE_BYTES,
            "Edited file exceeds size limit"
        );
        Ok(edit)
    }
}

enum Operation {
    Parameters(List),
    Documentation { range: Range<usize>, text: String },
}

struct Renderer<'a> {
    lang: Lang,
    layout: &'a Layout,
    budget: &'a Budget,
    operations: BTreeMap<usize, Operation>,
}

impl Renderer<'_> {
    fn region(&self, out: &mut Edit, range: Range<usize>, depth: usize) -> Result<()> {
        ensure!(depth <= 48, "Nested invocation limit reached");
        let mut cursor = range.start;
        for (&start, operation) in self.operations.range(range.clone()) {
            if start < cursor {
                continue;
            }
            self.budget.check()?;
            match operation {
                Operation::Parameters(list) => {
                    ensure!(list.range.end <= range.end, "Overlapping argument lists");
                    out.copy(cursor..list.range.start);
                    self.write_list(out, list, depth)?;
                    cursor = list.range.end;
                }
                Operation::Documentation { range: doc, text } => {
                    ensure!(doc.end <= range.end, "Overlapping documentation");
                    out.copy(cursor..doc.start);
                    out.after.push_str(text);
                    cursor = doc.end;
                }
            }
        }
        out.copy(cursor..range.end);
        Ok(())
    }

    fn write_list(&self, out: &mut Edit, list: &List, depth: usize) -> Result<()> {
        let parts = &list.parts;
        if let Some(first) = parts.first() {
            out.copy(list.range.start..first.start);
        }
        for (i, slot) in self.layout.slots.iter().enumerate() {
            if i != 0 {
                let next = i.min(parts.len().saturating_sub(1));
                if next > 0 {
                    let separator = parts[next - 1].end..parts[next].start;
                    out.after.push_str(&out.before[separator]);
                } else {
                    out.after.push_str(", ");
                }
            }
            match slot {
                Slot::Keep(index) => self.region(out, parts[*index].clone(), depth + 1)?,
                Slot::Add {
                    declaration,
                    argument,
                    kotlin,
                    ..
                } => out.after.push_str(if list.declaration {
                    declaration
                } else if self.lang == Lang::Kotlin {
                    kotlin
                } else {
                    argument
                }),
            }
            ensure!(
                out.after.len() as u64 <= MAX_FILE_BYTES,
                "Edited file exceeds size limit"
            );
        }
        if let Some(last) = parts.last() {
            out.copy(last.end..list.range.end);
        }
        Ok(())
    }
}
