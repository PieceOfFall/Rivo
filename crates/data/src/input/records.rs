//! Keep delimited preview rules separate from decoding and SQL interchange.
//! A projection that dropped a record never authorizes a partial import.
use super::{FileInfo, Format, Loaded, Source, Table, from_rows, types};
use anyhow::Result;
use rivo_core::Budget;
use std::borrow::Cow;

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Preview {
    Complete,
    Idea,
}

impl Source {
    pub(super) fn delimited(
        &self,
        text: &str,
        ext: &str,
        mut info: FileInfo,
        preview: Preview,
        budget: &Budget,
    ) -> Result<Loaded> {
        let format = self
            .csv_format
            .clone()
            .unwrap_or_else(|| Format::detect(text, ext));
        let skip = self.first_column_is_header.unwrap_or(false);
        let explicit = preview == Preview::Idea && self.csv_format.is_some();
        // A requested CRLF boundary cannot split a file containing LF
        // only. Preserve real CRLF input including quoted newlines.
        let normalized = explicit && !(format.record_separator == "\r\n" && text.contains("\r\n"));
        let input = if normalized && text.contains('\r') {
            Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
        } else {
            Cow::Borrowed(text)
        };
        let mut rows = format.records(&input, skip, normalized, budget)?;
        let header = self
            .first_row_is_header
            .unwrap_or_else(|| self.csv_format.is_some() || types::has_header(&rows));
        info.first_column_is_header = Some(skip);
        info.first_row_is_header = header;
        info.format = Some(format);
        if preview == Preview::Idea && header && rows.len() == 1 {
            return Ok(Loaded {
                table: Table::new(vec![])?,
                info,
            });
        }
        if explicit && let Some(first) = rows.first() {
            let width = first.len();
            let count = rows.len();
            rows.retain(|r| r.len() == width);
            info.skipped_records = count - rows.len();
            if width == 1 && skip {
                let mut table = Table::new(vec![])?;
                for _ in rows.into_iter().skip(usize::from(header)) {
                    table.push(vec![])?;
                }
                return Ok(Loaded { table, info });
            }
        }
        // Infer using labels before dropping them. A numeric row header
        // can be the only distinguishing feature in an all-text table.
        if skip {
            rows.retain_mut(|row| {
                row.remove(0);
                !row.is_empty()
            });
        }
        let table = from_rows(rows, header, &mut info.warnings)?;
        Ok(Loaded { table, info })
    }
}
