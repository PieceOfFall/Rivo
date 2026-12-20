//! The parser collapses HTML text before HtmlToMarkdownConverter sees
//! it. Keep its pending whitespace separate from Markdown line endings.
use super::{Doc, entities, html::Tag};
use anyhow::{Result, ensure};
use std::fmt::Write;

const MAX_DEPTH: usize = 64;
const MAX_OUTPUT: usize = 1_048_576;
const FENCE: &str = "```";

#[derive(Default)]
struct Table {
    first: bool,
    columns: usize,
    row: bool,
    cell: bool,
}

#[derive(Default)]
pub(super) struct Markdown {
    text: String,
    pending: bool,
    ignore_space: bool,
    paragraph: bool,
    pre: Option<usize>,
    quotes: usize,
    lists: Vec<usize>,
    tables: Vec<Table>,
    href: Option<String>,
}

impl Markdown {
    pub(super) fn preformatted() -> Self {
        Self {
            pre: Some(0),
            ..Default::default()
        }
    }
    /// JavaDocInfoHtmlPrinter starts a paragraph in the value cell
    /// except for parameter rows. The HTML parser closes any remaining
    /// open paragraph at the end of the cell.
    pub fn paragraph_cell() -> Self {
        Self {
            text: "\n".into(),
            paragraph: true,
            ignore_space: true,
            ..Self::default()
        }
    }

    pub fn check(&self) -> Result<()> {
        ensure!(
            self.text.len() <= MAX_OUTPUT,
            "Rendered Javadoc exceeds 1 MiB"
        );
        Ok(())
    }

    pub fn finish(mut self) -> Result<String> {
        while !self.lists.is_empty() {
            self.end_list();
        }
        while !self.tables.is_empty() {
            self.end_table();
        }
        if self.paragraph {
            self.line();
        }
        self.check()?;
        Ok(self.text)
    }

    fn newline(&mut self) {
        self.text.push('\n');
        for _ in 0..self.quotes {
            self.text.push_str("> ");
        }
    }

    fn ends_line(&self, count: usize) -> bool {
        let mut end = self.text.as_str();
        for _ in 0..count {
            for _ in 0..self.quotes {
                let Some(left) = end.strip_suffix("> ") else {
                    return false;
                };
                end = left;
            }
            let Some(left) = end.strip_suffix('\n') else {
                return false;
            };
            end = left;
        }
        true
    }

    fn line(&mut self) {
        if !self.text.is_empty() && !self.ends_line(1) {
            self.newline();
        }
    }

    fn block(&mut self) {
        self.pending = false;
        self.ignore_space = true;
    }

    fn flush_space(&mut self) {
        if self.pending {
            self.text.push(' ');
            self.pending = false;
            self.ignore_space = true;
        }
    }

    /// Content provided by an inline tag has already been escaped in the
    /// generator. Only text whitespace is significant at this stage.
    pub fn literal(&mut self, value: &str) {
        if let Some(start) = self.pre {
            let value = if start == self.text.len() {
                value.strip_prefix('\n').unwrap_or(value)
            } else {
                value
            };
            self.text.push_str(value);
            return;
        }
        for ch in value.chars() {
            if ch.is_ascii_whitespace() {
                self.pending = !self.ignore_space;
            } else {
                self.flush_space();
                self.text.push(ch);
                self.ignore_space = false;
            }
        }
    }

    pub fn inline(&mut self, value: &str) {
        self.flush_space();
        self.text.push_str(value);
        if !value.is_empty() {
            self.ignore_space = false;
        }
    }

    pub fn in_pre(&self) -> bool {
        self.pre.is_some()
    }

    pub fn code(&mut self, value: &str) {
        self.flush_space();
        self.text.push('`');
        self.literal(value);
        self.flush_space();
        self.text.push('`');
    }

    pub fn code_block(&mut self, value: &str) {
        if let Some(start) = self.pre
            && self.text[start..].trim().is_empty()
        {
            self.text.truncate(start);
        }
        self.block();
        self.line();
        self.text.push_str(FENCE);
        self.newline();
        self.text.push_str(value);
        self.line();
        self.text.push_str(FENCE);
        self.newline();
        if self.in_pre() {
            self.pre = Some(self.text.len());
        }
    }

    fn end_list(&mut self) {
        if self.lists.pop().is_some() {
            self.line();
            if !self.text.is_empty() && !self.ends_line(2) {
                self.newline();
            }
        }
    }

    fn end_cell(&mut self) {
        if let Some(table) = self.tables.last_mut()
            && table.cell
        {
            table.cell = false;
            self.text.push(' ');
        }
    }

    fn end_row(&mut self) {
        self.end_cell();
        let Some(table) = self.tables.last_mut().filter(|t| t.row) else {
            return;
        };
        table.row = false;
        let header = table.first;
        table.first = false;
        let columns = table.columns;
        self.text.push('|');
        self.newline();
        if header {
            for _ in 0..columns {
                self.text.push_str("| --- ");
            }
            self.text.push('|');
            self.newline();
        }
    }

    fn end_table(&mut self) {
        self.end_row();
        self.tables.pop();
        self.line();
    }

    fn tag(&mut self, tag: Tag<'_>, context: Option<&Doc<'_>>) -> Result<()> {
        let name = tag.name.as_ref();
        let end = tag.closing;
        match name {
            "p" => self.paragraph = !end,
            "ul" | "ol" | "li" | "pre" | "blockquote" | "div" | "dl" | "table" | "h1" | "h2"
            | "h3" | "h4" | "h5" | "h6" | "hr" => {
                if self.paragraph {
                    self.line();
                }
                self.paragraph = false;
            }
            _ => {}
        }
        match name {
            "blockquote" | "body" | "br" | "center" | "dd" | "dir" | "div" | "dl" | "dt"
            | "form" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "head" | "hr" | "html" | "li"
            | "menu" | "ol" | "p" | "pre" | "td" | "th" | "title" | "ul" => self.block(),
            "b" | "strong" | "i" | "em" | "s" | "strike" | "a" | "code" | "img" | "input"
            | "tt" | "span" | "font" | "small" | "big" | "sub" | "sup" | "kbd" | "u" | "var"
            | "samp" | "cite" | "table" | "tr" => self.flush_space(),
            _ => return Ok(()),
        }
        match name {
            "br" if !end => self.newline(),
            "b" | "strong" => self.text.push_str("**"),
            "i" | "em" => self.text.push('_'),
            "s" | "strike" => self.text.push_str("~~"),
            "p" | "div" if end || self.lists.is_empty() => self.line(),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if end {
                    self.line();
                } else {
                    for _ in b'0'..name.as_bytes()[1] {
                        self.text.push('#');
                    }
                    self.text.push(' ');
                }
            }
            "blockquote" if end => {
                self.quotes = self.quotes.saturating_sub(1);
                self.newline();
                self.newline();
            }
            "blockquote" => {
                ensure!(
                    self.quotes < MAX_DEPTH,
                    "Javadoc blockquote nesting exceeds limit"
                );
                self.quotes += 1;
                self.newline();
            }
            "ol" | "ul" if end => self.end_list(),
            "ol" | "ul" => {
                ensure!(
                    self.lists.len() < MAX_DEPTH,
                    "Javadoc list nesting exceeds limit"
                );
                self.lists.push(usize::from(name == "ol"));
            }
            "li" if end => self.line(),
            "li" if !self.lists.is_empty() => {
                self.line();
                for _ in 1..self.lists.len() {
                    self.text.push_str("    ");
                }
                if let Some(number) = self.lists.last_mut() {
                    if *number == 0 {
                        self.text.push_str("- ");
                    } else {
                        write!(self.text, "{number}. ")?;
                        *number += 1;
                    }
                }
            }
            "pre" if end => {
                if let Some(start) = self.pre.take()
                    && self.text[start..].ends_with('\n')
                    && !self.text[start..].ends_with("\n\n")
                {
                    self.text.pop();
                }
            }
            "pre" => self.pre = Some(self.text.len()),
            "code" if self.in_pre() => {
                self.line();
                self.text.push_str(FENCE);
                self.newline();
            }
            "code" => self.text.push('`'),
            "a" if end => {
                if let Some(url) = self.href.take() {
                    write!(self.text, "]({url})")?;
                }
            }
            "a" => {
                let url = tag.attribute("href").unwrap_or_default();
                let reference = match context {
                    Some(doc) => doc.relative_reference(&url)?,
                    None => None,
                };
                self.href = Some(reference.unwrap_or_else(|| url.into_owned()));
                self.text.push('[');
            }
            "img" if !end => {
                let alt = tag.attribute("alt").unwrap_or_default();
                let src = tag.attribute("src").unwrap_or_else(|| "null".into());
                write!(self.text, "![{alt}]({src})")?;
                self.ignore_space = false;
            }
            "input"
                if !end
                    && tag
                        .attribute("type")
                        .is_some_and(|t| t.eq_ignore_ascii_case("checkbox")) =>
            {
                self.text.push_str(if tag.attribute("checked").is_some() {
                    "[x] "
                } else {
                    "[ ] "
                });
                self.ignore_space = true;
            }
            "table" if end => self.end_table(),
            "table" => {
                ensure!(
                    self.tables.len() < MAX_DEPTH,
                    "Javadoc table nesting exceeds limit"
                );
                self.line();
                self.newline();
                self.tables.push(Table {
                    first: true,
                    ..Table::default()
                });
            }
            "tr" if end => self.end_row(),
            "tr" => {
                self.end_row();
                self.line();
                if let Some(table) = self.tables.last_mut() {
                    table.row = true;
                    table.columns = 0;
                }
            }
            "td" | "th" if end => self.end_cell(),
            "td" | "th" => {
                self.end_cell();
                if let Some(table) = self.tables.last_mut() {
                    table.row = true;
                    table.cell = true;
                    table.columns += 1;
                    self.text.push_str("| ");
                }
            }
            _ => {}
        }
        self.check()
    }

    pub fn html(&mut self, raw: &str) -> Result<()> {
        self.html_in(raw, None)
    }

    pub fn html_in(&mut self, mut raw: &str, context: Option<&Doc<'_>>) -> Result<()> {
        while let Some((left, tail)) = raw.split_once('<') {
            self.literal(&entities::decode(left));
            if let Some(comment) = tail.strip_prefix("!--") {
                raw = comment.split_once("-->").map_or("", |(_, rest)| rest);
            } else if let Some((tag, rest)) = Tag::parse(tail) {
                self.tag(tag, context)?;
                raw = rest;
            } else {
                self.literal("<");
                raw = tail;
            }
        }
        self.literal(&entities::decode(raw));
        self.check()
    }
}
