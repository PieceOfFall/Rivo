use super::{MAX_COLUMNS, MAX_ROWS, Row};
use anyhow::{Result, bail, ensure};
use rivo_core::Budget;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Format {
    pub value_separator: String,
    pub record_separator: String,
    pub quote: String,
    pub quote_escape: Option<String>,
    pub null_text: String,
    pub trim_whitespace: bool,
}

impl Format {
    pub fn detect(text: &str, extension: &str) -> Self {
        let mut counts = [0usize; 4];
        let separators = [',', '\t', ';', '|'];
        let mut quoted = false;
        for c in text.chars().take(65_536) {
            match c {
                '"' => quoted = !quoted,
                '\n' | '\r' if !quoted => break,
                _ if !quoted => {
                    if let Some(i) = separators.iter().position(|s| *s == c) {
                        counts[i] += 1;
                    }
                }
                _ => {}
            }
        }
        let i = counts
            .iter()
            .enumerate()
            .max_by_key(|(_, n)| *n)
            .map(|(i, _)| i)
            .unwrap_or_default();
        let delimiter = if extension == "tsv" {
            '\t'
        } else if counts[i] == 0 {
            ','
        } else {
            separators[i]
        };
        Self {
            value_separator: delimiter.to_string(),
            record_separator: if text.contains("\r\n") { "\r\n" } else { "\n" }.into(),
            quote: "\"".into(),
            quote_escape: Some("\"\"".into()),
            null_text: String::new(),
            trim_whitespace: false,
        }
    }

    pub fn parse(&self, text: &str, row_header: bool, budget: &Budget) -> Result<Vec<Row>> {
        self.records(text, row_header, false, budget)
    }

    pub(super) fn records(
        &self,
        text: &str,
        row_header: bool,
        explicit: bool,
        budget: &Budget,
    ) -> Result<Vec<Row>> {
        let separator = self.value_separator.as_str();
        let record = self.record_separator.as_str();
        let quote = if explicit && self.quote_escape.as_deref() == Some("") {
            ""
        } else {
            self.quote.as_str()
        };
        let default_escape = format!("{quote}{quote}");
        let escape = self.quote_escape.as_deref().unwrap_or(&default_escape);
        ensure!(
            !record.is_empty()
                && record != separator
                && (separator.is_empty() || separator != quote)
                && record != quote
                && [record, separator, quote, escape]
                    .iter()
                    .all(|s| s.len() <= 16),
            "Invalid separators or quotes"
        );
        let mut result = Vec::new();
        let mut row = Row::new();
        let mut field = String::new();
        let (mut inside, mut quoted, mut closed) = (false, false, false);
        let mut rest = text;
        let mut field_start = 0;
        let mut count = 0;
        let mut last_check = rest.len();
        loop {
            if last_check - rest.len() >= 32 * 1024 {
                budget.check()?;
                last_check = rest.len();
            }
            if inside {
                if !escape.is_empty() && escape != quote && rest.starts_with(escape) {
                    field.push_str(quote);
                    rest = &rest[escape.len()..];
                } else if let Some(tail) = rest.strip_prefix(quote) {
                    inside = false;
                    closed = true;
                    rest = tail;
                } else {
                    let Some(c) = rest.chars().next() else {
                        bail!("Unterminated quoted value")
                    };
                    field.push(c);
                    rest = &rest[c.len_utf8()..];
                }
                continue;
            }
            let eol = rest.strip_prefix(record).or_else(|| {
                (!explicit && matches!(record, "\n" | "\r\n"))
                    .then(|| {
                        rest.strip_prefix("\r\n")
                            .or_else(|| rest.strip_prefix('\n'))
                    })
                    .flatten()
            });
            // Empty denotes a single text field. Matching an empty
            // prefix would never advance the input.
            let column = if separator.is_empty() || eol.is_some() {
                None
            } else {
                rest.strip_prefix(separator)
            };
            if rest.is_empty() || eol.is_some() || column.is_some() {
                if rest.is_empty() && field.is_empty() && row.is_empty() && !quoted {
                    break;
                }
                let mut value = std::mem::take(&mut field);
                if self.trim_whitespace && !quoted {
                    value.truncate(value.trim_end().len());
                }
                row.push((quoted || value != self.null_text).then_some(value));
                count += 1;
                ensure!(
                    row.len() <= MAX_COLUMNS + usize::from(row_header) && count <= 700_000,
                    "Too many input fields"
                );
                quoted = false;
                closed = false;
                if let Some(tail) = column {
                    field_start = text.len() - tail.len();
                    rest = tail;
                    continue;
                }
                if !row.is_empty() {
                    result.push(std::mem::take(&mut row));
                }
                ensure!(result.len() <= MAX_ROWS + 1, "Too many input rows");
                if let Some(tail) = eol {
                    field_start = text.len() - tail.len();
                    rest = tail;
                    continue;
                }
                break;
            }
            if !quote.is_empty()
                && !quoted
                && field.is_empty()
                && rest.starts_with(quote)
                && (!explicit || text.len() - rest.len() == field_start)
            {
                quoted = true;
                inside = true;
                rest = &rest[quote.len()..];
                continue;
            }
            let ch = rest.chars().next().unwrap();
            if !(self.trim_whitespace && ch.is_whitespace() && (field.is_empty() || closed)) {
                if closed {
                    ensure!(explicit, "Unexpected characters following a quoted field");
                    // When the closing quote does not terminate this field
                    // the IDE preview keeps the literal token, including the
                    // original quote and escape spelling.
                    field.clear();
                    field.push_str(&text[field_start..text.len() - rest.len()]);
                    closed = false;
                    quoted = false;
                }
                field.push(ch);
            }
            rest = &rest[ch.len_utf8()..];
        }
        Ok(result)
    }
}
