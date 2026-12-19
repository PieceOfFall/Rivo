//! Java source comments are parsed locally. Keep block tags separate from
//! HTML and inline tags. The renderer never follows URLs or reads linked files.
mod blocks;
mod inline;
mod tags;
use super::Doc;
use anyhow::{Result, ensure};
use std::fmt::Write;

impl Doc<'_> {
    pub(super) fn comment(&self) -> Result<String> {
        let raw = rivo_syntax::javadoc::attached(
            &self.file.unit,
            &self.file.text,
            self.symbol().extent.start as usize,
            self.release,
        )
        .unwrap_or_default();
        ensure!(raw.len() <= 262144, "SDK comment exceeds 256 KiB");
        let comment = tags::Comment::parse(&raw)?;
        let mut text = String::new();
        if !comment.body.trim().is_empty() {
            text.push('\n');
            text += &self.body(comment.body.trim())?;
        }
        let mut rows = self.parents()?;
        rows.extend(self.sections(&comment)?);
        for (i, (title, value)) in rows.into_iter().enumerate() {
            if i == 0 {
                text.push('\n');
            }
            write!(text, "\n| \n{title}:\n | ")?;
            if matches!(title, "Params" | "Type parameters") {
                text += &value;
            } else {
                write!(text, "\n{value}\n")?;
            }
            text += " |";
            if i == 0 {
                text += "\n| --- | --- |";
            }
        }
        Ok(text)
    }
}
