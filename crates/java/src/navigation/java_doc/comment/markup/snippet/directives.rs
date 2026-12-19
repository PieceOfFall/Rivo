//! Line directives are independent of the snippet language. A trailing
//! colon schedules the directive after the current text. An inline end
//! closes a region after its line, unlike a standalone region delimiter.
use super::{Doc, Markdown};
use anyhow::{Result, ensure};
use regex::{Regex, RegexBuilder};
use std::{ops::Range, sync::LazyLock};

static MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?://|#|rem|REM|')\s*(@(?:start|end|highlight|replace|link)(?:\s.+)?)$").unwrap()
});
static TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^@(start|end|highlight|replace|link)\s*").unwrap());
static ATTR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^(\w+)\s*(?:=\s*(?:'([^']*)'|"([^"]*)"|(\S*)))?\s*"#).unwrap());
const LIMIT: usize = 1_048_576;

struct Directive<'a> {
    name: &'a str,
    region: Option<&'a str>,
    selector: Selector<'a>,
    replacement: Option<&'a str>,
    target: Option<&'a str>,
    plain: bool,
}

enum Selector<'a> {
    Whole,
    Literal(&'a str),
    Pattern(Regex),
}

struct Row {
    source: Range<usize>,
    newline: bool,
    actions: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Lines<'a> {
    rows: Vec<Row>,
    actions: Vec<Directive<'a>>,
    active: Vec<usize>,
    regions: Vec<&'a str>,
    selected: Option<&'a str>,
    marked: bool,
    operations: usize,
    patterns: usize,
}

impl<'a> Lines<'a> {
    fn push(&mut self, source: Range<usize>, newline: bool) -> Result<()> {
        if self
            .selected
            .is_none_or(|region| self.regions.contains(&region))
        {
            self.operations += self.active.len();
            ensure!(
                self.operations <= 65536 && self.rows.len() < 65536,
                "Too many snippet elements"
            );
            self.marked |= !self.active.is_empty();
            self.rows.push(Row {
                source,
                newline,
                actions: self.active.clone(),
            });
        }
        self.active.retain(|&id| self.actions[id].region.is_some());
        Ok(())
    }

    fn apply(&mut self, directives: &'a str) -> Result<()> {
        let mut rest = directives;
        while let Some(tag) = TAG.captures(rest) {
            let name = tag.get(1).unwrap().as_str();
            rest = &rest[tag[0].len()..];
            let mut directive = Directive {
                name,
                region: None,
                selector: Selector::Whole,
                replacement: None,
                target: None,
                plain: false,
            };
            let mut valid = true;
            while let Some(attr) = ATTR.captures(rest) {
                let key = attr.get(1).unwrap().as_str();
                let value = (2..=4)
                    .find_map(|i| attr.get(i))
                    .map(|m| m.as_str())
                    .unwrap_or_default();
                rest = &rest[attr[0].len()..];
                match key {
                    "region" => directive.region = Some(value),
                    "substring" if !value.is_empty() => {
                        directive.selector = Selector::Literal(value)
                    }
                    "regex" if value.len() <= 4096 => {
                        // Charge attempted compilations as well as retained patterns.
                        // Each retained pattern has its own lazy DFA cache.
                        ensure!(self.patterns < 64, "Too many snippet patterns");
                        self.patterns += 1;
                        match RegexBuilder::new(value)
                            .size_limit(1 << 17)
                            .dfa_size_limit(1 << 18)
                            .nest_limit(64)
                            .build()
                        {
                            Ok(regex) => directive.selector = Selector::Pattern(regex),
                            Err(_) => valid = false,
                        }
                    }
                    "type" => directive.plain = value == "linkplain",
                    "replacement" => directive.replacement = Some(value),
                    "target" => directive.target = Some(value),
                    _ => valid = false,
                }
            }
            if name == "end" {
                let position = if let Some(region) = directive.region {
                    self.regions.iter().position(|&r| r == region)
                } else {
                    self.regions.len().checked_sub(1)
                };
                if let Some(i) = position {
                    let region = self.regions.remove(i);
                    self.active
                        .retain(|&index| self.actions[index].region != Some(region));
                }
                continue;
            }
            if let Some(region) = directive.region {
                ensure!(self.regions.len() < 128, "Excessive snippet region nesting");
                self.regions.push(region);
            }
            if valid
                && match name {
                    "replace" => directive.replacement.is_some(),
                    "link" => directive.target.is_some(),
                    "highlight" => true,
                    _ => false,
                }
            {
                ensure!(
                    self.actions.len() < 1024 && self.active.len() < 128,
                    "Too many snippet directives"
                );
                self.active.push(self.actions.len());
                self.actions.push(directive);
            }
        }
        Ok(())
    }

    pub(super) fn parse(d: &Doc<'_>, text: &'a str, region: Option<&'a str>) -> Result<Self> {
        let mut output = Self {
            selected: region,
            ..Self::default()
        };
        let mut offset = 0;
        for (i, line) in text.split_inclusive('\n').enumerate() {
            if i % 64 == 0 {
                d.budget.check()?;
            }
            let end = offset + line.len();
            let raw = line.strip_suffix('\n').unwrap_or(line);
            if let Some(marker) = MARKER.captures(raw) {
                let command = marker.get(1).unwrap().as_str().trim_end();
                let before = &raw[..marker.get(0).unwrap().start()];
                let after = command.ends_with(':');
                let directives = command.strip_suffix(':').unwrap_or(command);
                let inline = !before.trim().is_empty();
                let late = after || inline && directives.starts_with("@end");
                if !late {
                    output.apply(directives)?;
                }
                if inline {
                    output.push(offset..offset + before.len(), true)?;
                }
                if late {
                    output.apply(directives)?;
                }
            } else {
                output.push(offset..end, false)?;
            }
            offset = end;
        }
        Ok(output)
    }

    pub(super) fn empty(&self) -> bool {
        self.rows.is_empty()
    }

    // A Java whitespace token is printed as a unit if any part of it
    // intersects the selected ranges, including indentation before @end.
    pub(super) fn java_ranges(&self, text: &str) -> Option<Vec<Range<usize>>> {
        if self.marked {
            return None;
        }
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for row in &self.rows {
            let range = row.source.clone();
            if let Some(last) = ranges.last_mut()
                && last.end == range.start
            {
                last.end = range.end;
            } else {
                ranges.push(range);
            }
        }
        let bytes = text.as_bytes();
        for range in &mut ranges {
            if bytes.get(range.start).is_some_and(u8::is_ascii_whitespace) {
                while range.start > 0 && bytes[range.start - 1].is_ascii_whitespace() {
                    range.start -= 1;
                }
            }
            if range.end > 0 && bytes[range.end - 1].is_ascii_whitespace() {
                while range.end < bytes.len() && bytes[range.end].is_ascii_whitespace() {
                    range.end += 1;
                }
            }
        }
        Some(ranges)
    }

    pub(super) fn rendered(&self, d: &Doc<'_>, text: &str) -> Result<String> {
        let common = if self.marked {
            self.rows
                .iter()
                .map(|r| &text[r.source.clone()])
                .filter(|s| !s.trim().is_empty())
                .map(|s| {
                    s.chars()
                        .take_while(|c| c.is_whitespace() && *c != '\n')
                        .count()
                })
                .min()
                .unwrap_or(0)
        } else {
            0
        };
        let mut out = Markdown::preformatted();
        let mut replaced = vec![false; self.actions.len()];
        let mut left = 16 * LIMIT;
        for (i, row) in self.rows.iter().enumerate() {
            if i % 64 == 0 {
                d.budget.check()?;
            }
            let mut value = &text[row.source.clone()];
            for _ in 0..common {
                let Some(ch) = value
                    .chars()
                    .next()
                    .filter(|c| c.is_whitespace() && *c != '\n')
                else {
                    break;
                };
                value = &value[ch.len_utf8()..];
            }
            let mut line = value.to_owned();
            if row.newline {
                line.push('\n');
            }
            for &id in &row.actions {
                let op = &self.actions[id];
                if op.name != "replace" {
                    continue;
                }
                ensure!(line.len() <= left, "Snippet processing limit exceeded");
                left -= line.len();
                if matches!(op.selector, Selector::Whole) && replaced[id] {
                    line.clear();
                } else {
                    line = op.transform(&line, d.budget)?;
                }
                replaced[id] = true;
            }
            for &id in &row.actions {
                let op = &self.actions[id];
                if op.name == "link" {
                    ensure!(line.len() <= left, "Snippet processing limit exceeded");
                    left -= line.len();
                    line = op.transform(&line, d.budget)?;
                }
            }
            out.html(&line)?;
            out.check()?;
        }
        out.finish()
    }
}

impl Directive<'_> {
    fn transform(&self, input: &str, budget: &rivo_core::Budget) -> Result<String> {
        budget.check()?;
        let mut out = String::new();
        let mut pos = 0;
        let mut matches = 0;
        let mut replace =
            |range: Range<usize>, captures: Option<&regex::Captures<'_>>| -> Result<()> {
                matches += 1;
                if matches % 128 == 0 {
                    budget.check()?;
                }
                ensure!(matches <= 65536, "Too many snippet matches");
                out.push_str(&input[pos..range.start]);
                let value = &input[range.clone()];
                if let Some(target) = self.target {
                    if self.plain {
                        out.push_str(&format!("[{value}](psi_element://{target})"));
                    } else {
                        out.push_str(&crate::documentation::type_link(value, target));
                    }
                } else if let Some(replacement) = self.replacement {
                    if let Some(groups) = captures {
                        // Matcher.replaceAll reads the longest valid numeric
                        // group. A letter after $1 belongs to the literal tail.
                        let mut rest = replacement;
                        while let Some(i) = rest.find(['\\', '$']) {
                            out.push_str(&rest[..i]);
                            let escape = rest.as_bytes()[i] == b'\\';
                            rest = &rest[i + 1..];
                            if escape {
                                if let Some(c) = rest.chars().next() {
                                    out.push(c);
                                    rest = &rest[c.len_utf8()..];
                                }
                            } else if let Some(named) =
                                rest.strip_prefix('{').and_then(|s| s.split_once('}'))
                            {
                                if let Some(group) = groups.name(named.0) {
                                    out.push_str(group.as_str());
                                }
                                rest = named.1;
                            } else {
                                let mut number = 0usize;
                                let mut digits = 0;
                                for ch in rest.bytes().take_while(u8::is_ascii_digit) {
                                    let next = number * 10 + usize::from(ch - b'0');
                                    if next >= groups.len() {
                                        break;
                                    }
                                    number = next;
                                    digits += 1;
                                }
                                if digits == 0 {
                                    out.push('$');
                                } else if let Some(group) = groups.get(number) {
                                    out.push_str(group.as_str());
                                }
                                rest = &rest[digits..];
                            }
                            ensure!(out.len() <= LIMIT, "Expanded snippet exceeds 1 MiB");
                        }
                        out.push_str(rest);
                    } else {
                        out.push_str(replacement);
                    }
                }
                ensure!(out.len() <= LIMIT, "Expanded snippet exceeds 1 MiB");
                pos = range.end;
                Ok(())
            };
        match &self.selector {
            Selector::Whole => replace(0..input.len(), None)?,
            Selector::Literal(token) => {
                for (start, _) in input.match_indices(token) {
                    replace(start..start + token.len(), None)?;
                }
            }
            Selector::Pattern(regex) => {
                let line = input.strip_suffix('\n').unwrap_or(input);
                for captures in regex.captures_iter(line) {
                    replace(captures.get(0).unwrap().range(), Some(&captures))?;
                }
            }
        }
        out.push_str(&input[pos..]);
        ensure!(out.len() <= LIMIT, "Expanded snippet exceeds 1 MiB");
        Ok(out)
    }
}
