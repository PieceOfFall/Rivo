use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::ops::Range;

pub fn normalized(text: &str) -> Cow<'_, str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Public positions follow IDEA (one-based line and UTF-16 column).
/// Parse trees and edits retain byte ranges in the original source.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug)]
pub struct Lines<'a> {
    source: &'a str,
    starts: Vec<usize>,
}

pub fn byte_offset(text: &str, units: usize) -> Result<usize> {
    let mut count = 0;
    for (i, c) in text.char_indices() {
        if count == units {
            return Ok(i);
        }
        count += c.len_utf16();
        ensure!(count <= units, "UTF-16 offset splits a surrogate pair");
    }
    ensure!(units == count, "Offset exceeds text length");
    Ok(text.len())
}

impl<'a> Lines<'a> {
    pub fn new(source: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(source.match_indices('\n').map(|(i, _)| i + 1));
        Self { source, starts }
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    fn start(&self, line: usize) -> Result<usize> {
        let i = line.checked_sub(1).context("Lines are 1-based")?;
        self.starts
            .get(i)
            .copied()
            .context("Line exceeds file length")
    }

    pub fn line(&self, line: usize) -> Result<&'a str> {
        let start = self.start(line)?;
        let end = self.starts.get(line).map_or(self.source.len(), |i| i - 1);
        let raw = &self.source[start..end];
        Ok(raw.strip_suffix('\r').unwrap_or(raw))
    }

    pub fn offset(&self, pos: Position) -> Result<usize> {
        let units = pos.column.checked_sub(1).context("Columns are 1-based")?;
        Ok(self.start(pos.line)? + byte_offset(self.line(pos.line)?, units)?)
    }

    pub fn position(&self, offset: usize) -> Result<Position> {
        ensure!(self.source.is_char_boundary(offset), "Invalid byte offset");
        let line = self.starts.partition_point(|&i| i <= offset);
        let column = self.source[self.starts[line - 1]..offset]
            .encode_utf16()
            .count()
            + 1;
        Ok(Position { line, column })
    }
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct ReadOptions {
    pub mode: Option<String>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
    pub start_line: Option<usize>,
    pub end_line: Option<usize>,
    pub start_column: Option<usize>,
    pub end_column: Option<usize>,
    pub start_offset: Option<usize>,
    pub end_offset: Option<usize>,
    pub max_lines: Option<usize>,
    pub context_lines: usize,
    pub max_levels: usize,
    pub include_siblings: bool,
    pub include_header: bool,
}

impl ReadOptions {
    pub fn render(&self, src: &str) -> Result<String> {
        let src = normalized(src);
        let doc = Lines::new(&src);
        let count = doc.line_count();
        let cap = self.max_lines.or(self.limit).unwrap_or(2000);
        ensure!(
            (1..=5000).contains(&cap),
            "limit must be between 1 and 5000"
        );
        let line = self.start_line.or(self.offset).unwrap_or(1);
        let mode = self.mode.as_deref().unwrap_or("slice");
        let mut cut = None;
        let (first, last) = match mode {
            "slice" if self.start_line.is_none() && self.max_lines.is_none() => {
                ensure!(line <= count, "offset exceeds file length");
                doc.start(line)?;
                if count + 1 - line > cap {
                    let from = line + cap / 2;
                    let to = count + 1 - (cap - cap / 2);
                    let mut rows = render_lines(&doc, line..from, None)?;
                    rows.push(format!("…{} lines truncated…", to - from));
                    rows.extend(render_lines(&doc, to..count + 1, None)?);
                    return Ok(rows.join("\n"));
                }
                (line, count)
            }
            "slice" => (line, count.min(line.saturating_add(cap - 1))),
            "lines" => (line, self.end_line.context("end_line is required")?),
            "line_columns" | "offsets" => {
                let span = if mode == "offsets" {
                    byte_offset(&src, self.start_offset.context("start_offset is required")?)?
                        ..byte_offset(&src, self.end_offset.context("end_offset is required")?)?
                } else {
                    let to = self.end_line.unwrap_or(line);
                    let start = doc.offset(Position {
                        line,
                        column: self.start_column.unwrap_or(1),
                    })?;
                    let end = match self.end_column {
                        Some(column) => doc.offset(Position { line: to, column })?,
                        None => doc.start(to)? + doc.line(to)?.len(),
                    };
                    start..end
                };
                ensure!(span.start <= span.end, "Reversed range");
                let a = doc.position(span.start)?.line;
                let end = doc.position(span.end)?;
                let b = if end.column == 1 && end.line > a {
                    end.line - 1
                } else {
                    end.line
                };
                cut = Some((a, b, span));
                (a, b)
            }
            "indentation" => self.indentation(&doc, line)?,
            _ => bail!("Unknown read mode: {mode}"),
        };
        ensure!(
            first > 0 && first <= last && last <= count,
            "Invalid line range"
        );
        let context = if matches!(mode, "lines" | "line_columns" | "offsets") {
            self.context_lines
        } else {
            0
        };
        let first = first
            .saturating_sub(context.min(cap.saturating_sub(last - first + 1) / 2))
            .max(1);
        let end = last.saturating_add(context).min(count).min(first + cap - 1);
        Ok(render_lines(&doc, first..end + 1, cut)?.join("\n"))
    }

    fn indentation(&self, doc: &Lines<'_>, line: usize) -> Result<(usize, usize)> {
        let depth = |s: &str| {
            s.chars()
                .take_while(|c| c.is_whitespace())
                .map(|c| if c == '\t' { 4 } else { 1 })
                .sum::<usize>()
        };
        let mut start = line;
        let mut d = depth(doc.line(start)?);
        let mut levels = self.max_levels;
        for i in (1..line).rev() {
            let s = doc.line(i)?;
            if s.trim().is_empty() {
                continue;
            }
            if depth(s) < d {
                if levels == 0 {
                    break;
                }
                levels -= 1;
                d = depth(s);
                start = i;
            } else if self.include_siblings {
                start = i;
            }
        }
        let mut end = start;
        for i in start + 1..=doc.line_count() {
            let s = doc.line(i)?;
            if s.trim().is_empty() {
                continue;
            }
            if depth(s) < d {
                break;
            }
            if depth(s) == d && !self.include_siblings && i > line {
                if s.trim_start().starts_with(['}', ']', ')']) {
                    end = i;
                }
                break;
            }
            end = i;
        }
        if self.include_header {
            while start > 1 {
                let prev = doc.line(start - 1)?.trim_start();
                if !["@", "//", "/*", "*", "#"]
                    .iter()
                    .any(|p| prev.starts_with(p))
                {
                    break;
                }
                start -= 1;
            }
        }
        Ok((start, end.max(line)))
    }
}

fn render_lines(
    doc: &Lines<'_>,
    range: Range<usize>,
    cut: Option<(usize, usize, Range<usize>)>,
) -> Result<Vec<String>> {
    range
        .map(|line| {
            let mut text = doc.line(line)?;
            if let Some((first, last, span)) = &cut
                && (*first..=*last).contains(&line)
            {
                let a = doc.start(line)?;
                let end = (a + text.len()).min(span.end);
                text = &doc.source[span.start.max(a)..end];
            }
            if text.len() > 2000 {
                let mut units = 0;
                if let Some((at, _)) = text.char_indices().find(|(_, c)| {
                    units += c.len_utf16();
                    units > 2000
                }) {
                    text = &text[..at]
                }
            }
            Ok(format!("L{line}: {text}"))
        })
        .collect()
}
