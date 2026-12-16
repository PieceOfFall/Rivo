//! Coordinates for reviewed source refactorings. Positions use one-based
//! UTF-16 columns and are converted to byte offsets once per fresh snapshot.
use crate::Stop;
use anyhow::Result;
use rivo_core::{Budget, Lines, Position, Project};
use rivo_java::Snapshot;
use rivo_syntax::{Lang, syntax_tree};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use tree_sitter::Tree;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub file_path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub start_column: Option<usize>,
    pub end_column: Option<usize>,
    pub new_name: String,
}

impl Request {
    pub(crate) fn range(&self, text: &str, invalid: fn() -> Stop) -> Result<Range<usize>> {
        let lines = Lines::new(text);
        let column = |line, column| {
            lines
                .offset(Position { line, column })
                .map_err(|e| Stop::new("invalid_selection", e.to_string()))
        };
        let start = column(self.start_line, self.start_column.unwrap_or(1))?;
        let end = match self.end_column {
            Some(col) => column(self.end_line, col)?,
            None => column(self.end_line, 1)? + lines.line(self.end_line)?.len(),
        };
        let raw = text.get(start..end).ok_or_else(invalid)?;
        let trimmed = raw.trim_matches([' ', '\t', '\r', '\n']);
        if trimmed.is_empty() {
            return Err(invalid().into());
        }
        let start = start + (raw.len() - raw.trim_start_matches([' ', '\t', '\r', '\n']).len());
        Ok(start..start + trimmed.len())
    }

    pub(crate) fn source(
        &self,
        project: &Project,
        db: &Snapshot,
        budget: &Budget,
    ) -> Result<(u32, String, Tree)> {
        let file = db
            .file(&self.file_path)
            .map_err(|e| Stop::new("invalid_target", e.to_string()))?;
        if db.unit(file).lang != Lang::Java {
            return Err(Stop::new("invalid_target", "Choose a Java source method.").into());
        }
        let source = db.files[file as usize].checked_text(project)?;
        let tree = syntax_tree(Lang::Java, &source, budget)?;
        if tree.root_node().has_error() || !db.unit(file).diagnostics.is_empty() {
            return Err(Stop::new(
                "invalid_syntax",
                "Fix syntax errors in the Java file first.",
            )
            .into());
        }
        Ok((file, source, tree))
    }
}
