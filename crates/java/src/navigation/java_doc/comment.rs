//! Javadoc section parsing and inheritance by parameter slot. A method can
//! change parameter names while retaining its inherited contract.
use super::{Doc, code_link};
use crate::SymbolId;
use anyhow::{Context, Result};
use rivo_syntax::Kind;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
enum CopiedFrom {
    Interface,
    Class,
    Field,
}

#[derive(Default)]
pub(super) struct Comment {
    pub text: String,
    copied_from: Option<(CopiedFrom, String, String, String)>,
    params: BTreeMap<String, String>,
    returns: String,
    has_return_tag: bool,
    throws: Vec<(String, String)>,
    authors: Vec<String>,
    since: Vec<String>,
    version: Vec<String>,
    deprecated: Vec<String>,
    see: Vec<String>,
    other: Vec<(String, String)>,
    bases: Vec<String>,
    overrides: Vec<String>,
}

impl Comment {
    pub fn parse(raw: &str) -> Self {
        let mut doc = Self::default();
        enum Target {
            Text,
            Param(String),
            Return,
            Throws(usize),
            Author(usize),
            Since(usize),
            Version(usize),
            Deprecated(usize),
            See(usize),
            Other(usize),
        }
        let mut target = Target::Text;
        let mut in_pre = false;
        for raw_line in raw.lines() {
            let trimmed = raw_line.trim();
            let lower = trimmed.to_ascii_lowercase();
            let had_pre = in_pre;
            if let Some(open) = lower.rfind("<pre>") {
                let close = lower.rfind("</pre>");
                in_pre = close.is_none_or(|c| c < open);
            } else if lower.contains("</pre>") {
                in_pre = false;
            }
            let line = if had_pre && in_pre { raw_line } else { trimmed };
            if !had_pre && let Some(tag) = trimmed.strip_prefix('@') {
                let (kind, body) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
                let body = body.trim();
                match kind {
                    "param" => {
                        let (name, text) =
                            body.split_once(char::is_whitespace).unwrap_or((body, ""));
                        let entry = doc.params.entry(name.to_owned()).or_default();
                        if !entry.is_empty() && !text.trim().is_empty() {
                            entry.push('\n');
                        }
                        entry.push_str(text.trim());
                        target = Target::Param(name.to_owned());
                    }
                    "return" => {
                        doc.has_return_tag = true;
                        if !doc.returns.is_empty() && !body.is_empty() {
                            doc.returns.push('\n');
                        }
                        doc.returns.push_str(body);
                        target = Target::Return;
                    }
                    "throws" | "exception" => {
                        let (ex, desc) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
                        doc.throws.push((ex.to_owned(), desc.trim().to_owned()));
                        target = Target::Throws(doc.throws.len() - 1);
                    }
                    "author" => {
                        doc.authors.push(body.to_owned());
                        target = Target::Author(doc.authors.len() - 1);
                    }
                    "since" => {
                        doc.since.push(body.to_owned());
                        target = Target::Since(doc.since.len() - 1);
                    }
                    "version" => {
                        doc.version.push(body.to_owned());
                        target = Target::Version(doc.version.len() - 1);
                    }
                    "deprecated" => {
                        doc.deprecated.push(body.to_owned());
                        target = Target::Deprecated(doc.deprecated.len() - 1);
                    }
                    "see" => {
                        doc.see.push(body.to_owned());
                        target = Target::See(doc.see.len() - 1);
                    }
                    _ => {
                        doc.other.push((kind.to_owned(), body.to_owned()));
                        target = Target::Other(doc.other.len() - 1);
                    }
                }
            } else {
                let buf = match &target {
                    Target::Text => &mut doc.text,
                    Target::Param(name) => doc.params.entry(name.clone()).or_default(),
                    Target::Return => &mut doc.returns,
                    Target::Throws(i) => &mut doc.throws[*i].1,
                    Target::Author(i) => &mut doc.authors[*i],
                    Target::Since(i) => &mut doc.since[*i],
                    Target::Version(i) => &mut doc.version[*i],
                    Target::Deprecated(i) => &mut doc.deprecated[*i],
                    Target::See(i) => &mut doc.see[*i],
                    Target::Other(i) => &mut doc.other[*i].1,
                };
                if !buf.is_empty() {
                    buf.push('\n');
                }
                buf.push_str(line);
            }
        }
        doc
    }

    pub fn parameter(&self, name: &str, d: &Doc<'_>) -> Option<String> {
        let text = format_inline(self.params.get(name)?.trim(), d);
        Some(format!("\u{60}{name}\u{60} – {text}"))
    }

    pub fn render(&self, d: &Doc<'_>) -> String {
        let mut text = String::new();
        let body = format_inline(self.text.trim(), d);
        if !body.is_empty() {
            text.push('\n');
            text.push_str(&body);
        }
        let symbol = d.db.symbol(d.id);
        let mut rows: Vec<(String, String)> = vec![];
        if let Some((kind, simple, fqn, desc)) = &self.copied_from {
            let heading = match kind {
                CopiedFrom::Interface => "From interface",
                CopiedFrom::Class => "From class",
                CopiedFrom::Field => "From field",
            };
            let formatted = format_inline_cell(desc.trim(), d);
            rows.push((
                heading.to_owned(),
                format!("\n{}\n{formatted}\n", code_link(simple, fqn)),
            ));
        }
        if !self.bases.is_empty() {
            rows.push((
                "Specified by".to_owned(),
                format!("\n{}\n", self.bases.join("\n")),
            ));
        }
        if !self.overrides.is_empty() {
            rows.push((
                "Overrides".to_owned(),
                format!("\n{}\n", self.overrides.join("\n")),
            ));
        }
        if !self.deprecated.is_empty() {
            let content = self
                .deprecated
                .iter()
                .map(|s| format_inline(s.trim(), d))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            if !content.is_empty() {
                rows.push(("Deprecated".to_owned(), format!("\n{content}\n")));
            }
        }
        let params = symbol
            .params
            .iter()
            .filter_map(|p| self.parameter(&p.name, d))
            .collect::<Vec<_>>();
        if !params.is_empty() {
            rows.push(("Params".to_owned(), params.join("\n")));
        }
        let type_params = symbol
            .type_params
            .iter()
            .filter_map(|tp| {
                let key = format!("<{tp}>");
                let text = format_inline(self.params.get(&key)?.trim(), d);
                Some(format!("\u{60}{key}\u{60} – {text}"))
            })
            .collect::<Vec<_>>();
        if !type_params.is_empty() {
            rows.push(("Type parameters".to_owned(), type_params.join("\n")));
        }
        let returns = format_inline(self.returns.trim(), d);
        if !returns.is_empty() {
            rows.push(("Returns".to_owned(), format!("\n{returns}\n")));
        } else if self.has_return_tag {
            rows.push(("Returns".to_owned(), "\n".to_owned()));
        }
        // Throws section: @throws/@exception tags followed by undocumented declared exceptions
        // (`JavaDocInfoGenerator.generateThrowsSection`).
        let mut throws_lines = Vec::new();
        let mut documented_ex = BTreeSet::new();
        for (ex, desc) in &self.throws {
            let ex = ex.trim();
            if ex.is_empty() {
                continue;
            }
            let fqn = d.target(d.id, ex);
            let simple = ex.rsplit('.').next().unwrap_or(ex);
            let link = match &fqn {
                Some(target) => {
                    documented_ex.insert(target.clone());
                    code_link(simple, target)
                }
                None => {
                    documented_ex.insert(ex.to_owned());
                    format!("\u{60}{simple}\u{60}")
                }
            };
            let desc = format_inline(desc.trim(), d);
            if desc.is_empty() {
                throws_lines.push(link);
            } else {
                throws_lines.push(format!("{link} – {desc}"));
            }
        }
        if symbol.kind.callable() {
            for ex in d.db.unit(d.id.file).declared_exceptions(d.id.local) {
                let fqn = d.target(d.id, ex);
                let key = fqn.as_deref().unwrap_or(ex.as_str());
                if documented_ex.contains(key) || documented_ex.contains(ex.as_str()) {
                    continue;
                }
                let simple = ex.rsplit('.').next().unwrap_or(ex);
                let link = match &fqn {
                    Some(target) => code_link(simple, target),
                    None => format!("\u{60}{simple}\u{60}"),
                };
                throws_lines.push(link);
            }
        }
        if !throws_lines.is_empty() {
            rows.push((
                "Throws".to_owned(),
                format!("\n{}\n", throws_lines.join("\n")),
            ));
        }
        if !self.since.is_empty() {
            let joined = self
                .since
                .iter()
                .map(|s| format_inline(s.trim(), d))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            if !joined.is_empty() {
                rows.push(("Since".to_owned(), format!("\n{joined}\n")));
            }
        }
        if !self.version.is_empty() {
            let joined = self
                .version
                .iter()
                .map(|s| format_inline(s.trim(), d))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            if !joined.is_empty() {
                rows.push(("Version".to_owned(), format!("\n{joined}\n")));
            }
        }
        if !self.authors.is_empty() {
            let joined = self
                .authors
                .iter()
                .map(|s| format_inline(s.trim(), d))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            if !joined.is_empty() {
                rows.push(("Author".to_owned(), format!("\n{joined}\n")));
            }
        }
        if !self.see.is_empty() {
            let joined = self
                .see
                .iter()
                .map(|s| format_see_tag(s.trim(), d))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(",\n");
            if !joined.is_empty() {
                rows.push(("See Also".to_owned(), format!("\n{joined}\n")));
            }
        }
        for (name, value) in &self.other {
            let val = format_inline(value.trim(), d);
            rows.push((name.clone(), format!("\n{val}\n")));
        }
        for (i, (heading, content)) in rows.iter().enumerate() {
            if i == 0 {
                text.push('\n');
            }
            let suffix = if heading == "Deprecated" { "" } else { ":" };
            text.push_str(&format!("\n| \n{heading}{suffix}\n | {content} |"));
            if i == 0 {
                text.push_str("\n| --- | --- |");
            }
        }
        text
    }
}

/// Format inline Javadoc HTML and `{@code}` / `{@link}` / `{@literal}` tags
/// while collapsing soft line breaks inside paragraphs, preserving `<pre>` blocks,
/// and keeping `<p>` / `<br>` as single line breaks matching IDEA's `HtmlToMarkdown`.
fn format_inline(raw: &str, d: &Doc<'_>) -> String {
    format_inline_with_para_sep(raw, d, "\n")
}

fn format_inline_cell(raw: &str, d: &Doc<'_>) -> String {
    format_inline_with_para_sep(raw, d, "\n")
}

fn format_inline_with_para_sep(raw: &str, d: &Doc<'_>, para_sep: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let normalized = raw.replace("\r\n", "\n");
    if !normalized.contains("<pre>") && !normalized.contains("<PRE>") {
        return format_non_pre(&normalized, d, para_sep);
    }
    // Split `<pre>...</pre>` segments so internal newlines & spaces are preserved
    // while surrounding HTML prose is normalized normally.
    let mut out = String::with_capacity(normalized.len());
    let mut rest = normalized.as_str();
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        let Some(open) = lower.find("<pre>") else {
            let chunk = format_non_pre(rest, d, para_sep);
            if !out.is_empty() && !chunk.is_empty() && !out.ends_with(['\n', ' ']) {
                out.push(' ');
            }
            out.push_str(&chunk);
            break;
        };
        let before = &rest[..open];
        let ends_with_para = before.trim_end().to_ascii_lowercase().ends_with("</p>")
            || before.trim_end().to_ascii_lowercase().ends_with("<p>");
        let before_fmt = format_non_pre(before, d, para_sep);
        if !before_fmt.is_empty() {
            if !out.is_empty() && !out.ends_with(['\n', ' ']) {
                out.push(' ');
            }
            out.push_str(&before_fmt);
        }
        let after_open = &rest[open + 5..];
        let after_lower = after_open.to_ascii_lowercase();
        let (pre_body, remaining) = match after_lower.find("</pre>") {
            Some(close) => (&after_open[..close], &after_open[close + 6..]),
            None => (after_open, ""),
        };
        let had_trailing_nl = pre_body.ends_with('\n');
        let pre_trimmed = pre_body
            .strip_prefix('\n')
            .unwrap_or(pre_body)
            .trim_end_matches('\n');
        let pre_rendered = expand_inline_tags(&decode_html_entities(pre_trimmed), d);
        if !out.is_empty() && !pre_rendered.is_empty() {
            if ends_with_para {
                out.push('\n');
            } else if !out.ends_with(['\n', ' ']) && !pre_rendered.starts_with(' ') {
                out.push(' ');
            }
        }
        out.push_str(&pre_rendered);
        if had_trailing_nl && !pre_rendered.is_empty() && remaining.trim().is_empty() {
            out.push_str("\n ");
        }
        rest = remaining;
    }
    out
}

fn convert_html_anchors(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = find_anchor_open(rest) {
        out.push_str(&rest[..open]);
        let after_a = &rest[open..];
        let Some(tag_end) = after_a.find('>') else {
            out.push_str(after_a);
            return out;
        };
        let open_tag = &after_a[..tag_end];
        let after_tag = &after_a[tag_end + 1..];
        let Some(close) = find_ascii_ci(after_tag, "</a>") else {
            out.push_str(&after_a[..tag_end + 1]);
            rest = after_tag;
            continue;
        };
        let label = after_tag[..close].trim();
        let href = extract_href(open_tag);
        match href {
            Some(url) if !label.is_empty() => {
                out.push('[');
                out.push_str(label);
                out.push_str("](");
                out.push_str(url);
                out.push(')');
            }
            _ => {
                out.push_str(label);
            }
        }
        rest = &after_tag[close + 4..];
    }
    out.push_str(rest);
    out
}

fn find_anchor_open(haystack: &str) -> Option<usize> {
    let bytes = haystack.as_bytes();
    if bytes.len() < 3 {
        return None;
    }
    for i in 0..=bytes.len() - 3 {
        if bytes[i] == b'<'
            && matches!(bytes[i + 1], b'a' | b'A')
            && bytes[i + 2].is_ascii_whitespace()
        {
            return Some(i);
        }
    }
    None
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let n = needle.len();
    if n == 0 || haystack.len() < n {
        return None;
    }
    for i in 0..=haystack.len() - n {
        if haystack.is_char_boundary(i)
            && haystack.is_char_boundary(i + n)
            && haystack[i..i + n].eq_ignore_ascii_case(needle)
        {
            return Some(i);
        }
    }
    None
}

fn extract_href(tag: &str) -> Option<&str> {
    let pos = find_ascii_ci(tag, "href")?;
    let rest = tag[pos + 4..].trim_start().strip_prefix('=')?.trim_start();
    let quote = rest.as_bytes().first().copied()?;
    if quote == b'"' || quote == b'\'' {
        let inner = &rest[1..];
        let end = inner.find(quote as char)?;
        Some(inner[..end].trim())
    } else {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        Some(rest[..end].trim())
    }
}

fn resolve_enclosing_member_owner(d: &Doc<'_>, member_part: Option<&str>) -> Option<String> {
    let start =
        d.db.owner_type(d.id)
            .or_else(|| d.db.symbol(d.id).kind.is_type().then_some(d.id))?;
    let Some(member_raw) = member_part else {
        return Some(d.db.fqn(start));
    };
    let member_name = member_raw.split('(').next().unwrap_or(member_raw).trim();
    if member_name.is_empty() {
        return Some(d.db.fqn(start));
    }
    let mut cur = Some(start);
    while let Some(ty) = cur {
        let unit = d.db.unit(ty.file);
        if unit
            .symbols
            .iter()
            .any(|s| s.owner == Some(ty.local) && s.name == member_name)
        {
            return Some(d.db.fqn(ty));
        }
        cur = d.db.symbol(ty).owner.map(|local| SymbolId {
            file: ty.file,
            local,
        });
    }
    Some(d.db.fqn(start))
}

fn qualify_member_sig(member: &str, d: &Doc<'_>) -> String {
    let Some(open) = member.find('(') else {
        return member.to_owned();
    };
    let Some(close) = member.rfind(')') else {
        return member.to_owned();
    };
    if close <= open {
        return member.to_owned();
    }
    let name = &member[..open];
    let params_raw = member[open + 1..close].trim();
    if params_raw.is_empty() {
        return format!("{name}()");
    }
    let qualified: Vec<String> = params_raw
        .split(',')
        .map(|part| {
            let p = part.trim();
            // Javadoc parameter may include an optional parameter name (`String foo`).
            let ty_tok = p.split_whitespace().next().unwrap_or(p);
            let is_varargs = ty_tok.ends_with("...");
            let core = ty_tok.trim_end_matches("...");
            let base = core.trim_end_matches("[]");
            let arr = &core[base.len()..];
            let fqn = d.target(d.id, base).unwrap_or_else(|| base.to_owned());
            if is_varargs {
                format!("{fqn}{arr}...")
            } else {
                format!("{fqn}{arr}")
            }
        })
        .collect();
    format!("{name}({})", qualified.join(", "))
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&nbsp;", "\u{a0}")
}

fn format_non_pre(raw: &str, d: &Doc<'_>, para_sep: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    const HARD_BREAK: char = '\u{000b}';
    const PARA_BREAK: char = '\u{000c}';
    let mut text = convert_html_anchors(raw);
    for br in ["<br>", "<br/>", "<br />", "<BR>", "<BR/>", "<BR />"] {
        text = text.replace(br, "\u{000b}");
    }
    for (from, to) in [
        ("<p>", "\u{000c}"),
        ("<P>", "\u{000c}"),
        ("</p>", "\u{000c}"),
        ("</P>", "\u{000c}"),
        ("<em>", "_"),
        ("</em>", "_"),
        ("<i>", "_"),
        ("</i>", "_"),
        ("<strong>", "**"),
        ("</strong>", "**"),
        ("<b>", "**"),
        ("</b>", "**"),
        ("<code>", "`"),
        ("</code>", "`"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
        ("&quot;", "\""),
        ("&nbsp;", "\u{a0}"),
    ] {
        text = text.replace(from, to);
    }
    let mut paragraphs = Vec::new();
    for para in text.split(PARA_BREAK) {
        let mut hard_lines = Vec::new();
        for segment in para.split(HARD_BREAK) {
            let joined = segment
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if !joined.is_empty() {
                hard_lines.push(expand_inline_tags(&collapse_spaces(&joined), d));
            }
        }
        if !hard_lines.is_empty() {
            paragraphs.push(hard_lines.join("\n"));
        }
    }
    paragraphs.join(para_sep)
}

/// Collapse runs of ASCII spaces/tabs outside `{@code ...}` and backtick spans
/// into a single space, matching HTML whitespace normalization.
fn collapse_spaces(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_backtick = false;
    let mut brace_code = 0usize;
    let mut prev_space = false;
    while let Some(ch) = chars.next() {
        if !in_backtick && brace_code == 0 && ch == '{' && chars.peek() == Some(&'@') {
            let rest: String = chars.clone().take(6).collect();
            if rest.starts_with("@code") && rest.chars().nth(5).is_some_and(char::is_whitespace) {
                brace_code = 1;
                prev_space = false;
                out.push(ch);
                continue;
            }
        }
        if brace_code > 0 {
            if ch == '{' {
                brace_code += 1;
            } else if ch == '}' {
                brace_code -= 1;
            }
            out.push(ch);
            continue;
        }
        if ch == '`' {
            in_backtick = !in_backtick;
            prev_space = false;
            out.push(ch);
            continue;
        }
        if !in_backtick && (ch == ' ' || ch == '\t') {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            prev_space = false;
            out.push(ch);
        }
    }
    out
}

fn expand_inline_tags(input: &str, d: &Doc<'_>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some((before, tag)) = rest.split_once("{@") {
        out.push_str(before);
        let Some((item, after)) = tag.split_once('}') else {
            out.push_str("{@");
            rest = tag;
            break;
        };
        let (kind, data) = item.split_once(char::is_whitespace).unwrap_or((item, ""));
        let data = data.trim();
        match kind {
            "code" => {
                out.push('`');
                out.push_str(data);
                out.push('`');
            }
            "literal" => out.push_str(data),
            "link" | "linkplain" => {
                out.push_str(&format_link_tag(data, kind == "linkplain", d));
            }
            _ => {}
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn format_link_tag(data: &str, plain: bool, d: &Doc<'_>) -> String {
    let (target_raw, label_opt) = split_link_target(data);
    if target_raw.is_empty() {
        return String::new();
    }
    let (ty_part, member_part) = target_raw
        .split_once('#')
        .map_or((target_raw, None), |(t, m)| (t, Some(m)));
    let resolved_fqn = if ty_part.is_empty() {
        resolve_enclosing_member_owner(d, member_part)
    } else if member_part.is_none() && d.is_type_param_in_scope(d.id, ty_part) {
        Some(ty_part.to_owned())
    } else {
        d.target(d.id, ty_part)
    };
    let default_label = match (ty_part.is_empty(), member_part) {
        (true, Some(m)) => m.to_owned(),
        (false, Some(m)) => format!("{ty_part}.{m}"),
        (false, None) => ty_part.to_owned(),
        (true, None) => String::new(),
    };
    let label = label_opt.unwrap_or(&default_label);
    let Some(fqn) = resolved_fqn else {
        return label.to_owned();
    };
    let href = match member_part {
        Some(m) => format!("{fqn}#{}", qualify_member_sig(m, d)),
        None => fqn,
    };
    if plain {
        format!("[{label}](psi_element://{href})")
    } else {
        code_link(label, &href)
    }
}

fn format_see_tag(data: &str, d: &Doc<'_>) -> String {
    if data.starts_with('<') || data.starts_with('"') {
        format_inline(data, d)
    } else {
        let (_, has_label) = split_link_target(data);
        format_link_tag(data, has_label.is_some(), d)
    }
}

fn split_link_target(data: &str) -> (&str, Option<&str>) {
    let mut paren_depth = 0usize;
    for (idx, ch) in data.char_indices() {
        match ch {
            '(' => paren_depth += 1,
            ')' => paren_depth = paren_depth.saturating_sub(1),
            c if c.is_whitespace() && paren_depth == 0 => {
                let target = &data[..idx];
                let label = data[idx..].trim();
                return (target, (!label.is_empty()).then_some(label));
            }
            _ => {}
        }
    }
    (data, None)
}

fn fill(local: &mut String, parent: &str, remaining: &mut usize) -> Result<()> {
    let empty = local.trim().is_empty();
    let copies = if empty {
        1
    } else {
        local.matches("{@inheritDoc}").count()
    };
    *remaining = remaining
        .checked_sub(copies.saturating_mul(parent.len()))
        .context("Inherited Javadoc exceeds 1 MiB")?;
    if empty {
        *local = parent.to_owned();
    } else if copies > 0 {
        *local = local.replace("{@inheritDoc}", parent);
    }
    Ok(())
}

impl Doc<'_> {
    pub(super) fn comment(&self) -> Result<Comment> {
        let s = self.db.symbol(self.id);
        let mut doc =
            Comment::parse(&super::super::doc_comment(self.text, s.extent.start as usize).1);
        if s.kind != Kind::Method {
            return Ok(doc);
        }
        let has_local_desc = !doc.text.trim().is_empty();
        if s.has_flag("private") || s.has_flag("static") {
            if !has_local_desc
                && let Some((field_name, field_target, field_doc)) =
                    self.getter_or_setter_field_doc()?
            {
                doc.copied_from = Some((CopiedFrom::Field, field_name, field_target, field_doc));
            }
            return Ok(doc);
        }
        let owner_is_interface = self
            .db
            .owner_type(self.id)
            .is_some_and(|owner| self.db.symbol(owner).kind == Kind::Interface);
        let mut remaining: usize = 1_048_576;
        let mut seen_owners = BTreeSet::new();
        let mut base_entries: Vec<(String, String)> = Vec::new();
        let mut override_entries: Vec<(String, String)> = Vec::new();
        for (i, &id) in self.db.named(&s.name).iter().enumerate() {
            if i % 64 == 0 {
                self.budget.check()?;
            }
            if base_entries.len() + override_entries.len() >= 32 {
                break;
            }
            if !self.resolver.overrides(self.id, id) {
                continue;
            }
            let Some(owner) = self.db.owner_type(id) else {
                continue;
            };
            let origin = self.db.symbol(id);
            let parent = self.db.symbol(owner);
            let class = self.db.fqn(owner);
            seen_owners.insert(class.clone());
            let file = &self.db.files[id.file as usize];
            let src = file.checked_text(self.project)?;
            let comment =
                Comment::parse(&super::super::doc_comment(&src, origin.extent.start as usize).1);
            if !has_local_desc && doc.copied_from.is_none() && !comment.text.trim().is_empty() {
                remaining = remaining
                    .checked_sub(comment.text.len())
                    .context("Inherited Javadoc exceeds 1 MiB")?;
                doc.copied_from = Some((
                    if parent.kind == Kind::Interface {
                        CopiedFrom::Interface
                    } else {
                        CopiedFrom::Class
                    },
                    parent.name.clone(),
                    class.clone(),
                    comment.text.clone(),
                ));
            } else if has_local_desc {
                fill(&mut doc.text, &comment.text, &mut remaining)?;
            }
            fill(&mut doc.returns, &comment.returns, &mut remaining)?;
            for (p, original) in s.params.iter().zip(&origin.params) {
                if let Some(inherited) = comment.params.get(&original.name) {
                    fill(
                        doc.params.entry(p.name.clone()).or_default(),
                        inherited,
                        &mut remaining,
                    )?;
                }
            }
            for (tp, original_tp) in s.type_params.iter().zip(&origin.type_params) {
                let src_key = format!("<{original_tp}>");
                if let Some(inherited) = comment.params.get(&src_key) {
                    let dst_key = format!("<{tp}>");
                    fill(
                        doc.params.entry(dst_key).or_default(),
                        inherited,
                        &mut remaining,
                    )?;
                }
            }
            let is_abstract = parent.kind == Kind::Interface || origin.has_flag("abstract");
            let kind = if parent.kind == Kind::Interface {
                "interface"
            } else {
                "class"
            };
            let target = self.method_target(id, &class);
            let entry = format!(
                "{} in {kind} {}",
                code_link(&s.name, &target),
                code_link(&parent.name, &class)
            );
            if is_abstract && !owner_is_interface {
                base_entries.push((parent.name.clone(), entry));
            } else if owner_is_interface == is_abstract {
                override_entries.push((parent.name.clone(), entry));
            }
        }
        // Also search external library / SDK super-types (`Specified by:` / `Overrides:` /
        // inherited Javadoc from JDK `src.zip` or library source attachments).
        if base_entries.len() + override_entries.len() < 32
            && let Some(owner) = self.db.owner_type(self.id)
        {
            let external_parents = self.external_parent_fqns(owner);
            if !external_parents.is_empty() {
                for ext in (self.external_supers)(&external_parents, &s.name, s.params.len()) {
                    if base_entries.len() + override_entries.len() >= 32 {
                        break;
                    }
                    if !seen_owners.insert(ext.owner_fqn.clone()) {
                        continue;
                    }
                    // Only fall back to implicit `java.lang.Object` when no closer concrete
                    // superclass already overrides the method.
                    if ext.owner_fqn == "java.lang.Object" && !override_entries.is_empty() {
                        continue;
                    }
                    if let Some(raw_doc) = &ext.raw_doc {
                        let comment = Comment::parse(raw_doc);
                        if !has_local_desc
                            && doc.copied_from.is_none()
                            && !comment.text.trim().is_empty()
                        {
                            remaining = remaining
                                .checked_sub(comment.text.len())
                                .context("Inherited Javadoc exceeds 1 MiB")?;
                            doc.copied_from = Some((
                                if ext.owner_is_interface {
                                    CopiedFrom::Interface
                                } else {
                                    CopiedFrom::Class
                                },
                                ext.owner_simple.clone(),
                                ext.owner_fqn.clone(),
                                comment.text.clone(),
                            ));
                        } else if has_local_desc {
                            fill(&mut doc.text, &comment.text, &mut remaining)?;
                        }
                        fill(&mut doc.returns, &comment.returns, &mut remaining)?;
                        for (p, original_name) in s.params.iter().zip(&ext.param_names) {
                            if let Some(inherited) = comment.params.get(original_name) {
                                fill(
                                    doc.params.entry(p.name.clone()).or_default(),
                                    inherited,
                                    &mut remaining,
                                )?;
                            }
                        }
                    }
                    let is_abstract = ext.method_is_abstract;
                    let kind = if ext.owner_is_interface {
                        "interface"
                    } else {
                        "class"
                    };
                    let target = format!(
                        "{}#{}({})",
                        ext.owner_fqn,
                        s.name,
                        ext.param_types.join(", ")
                    );
                    let entry = format!(
                        "{} in {kind} {}",
                        code_link(&s.name, &target),
                        code_link(&ext.owner_simple, &ext.owner_fqn)
                    );
                    if is_abstract && !owner_is_interface {
                        base_entries.push((ext.owner_simple, entry));
                    } else if owner_is_interface == is_abstract {
                        override_entries.push((ext.owner_simple, entry));
                    }
                }
            }
        }
        // Mirrors `JavaDocInfoGenerator.generateDocInfoCore`: if a getter/setter has no own
        // description and no inherited super-method description, copy Javadoc from its backing field.
        if !has_local_desc
            && doc.copied_from.is_none()
            && let Some((field_name, field_target, field_doc)) =
                self.getter_or_setter_field_doc()?
        {
            doc.copied_from = Some((CopiedFrom::Field, field_name, field_target, field_doc));
        }
        base_entries.sort_by(|a, b| a.0.cmp(&b.0));
        override_entries.sort_by(|a, b| a.0.cmp(&b.0));
        doc.bases = base_entries.into_iter().map(|(_, e)| e).collect();
        doc.overrides = override_entries.into_iter().map(|(_, e)| e).collect();
        Ok(doc)
    }

    fn getter_or_setter_field_doc(&self) -> Result<Option<(String, String, String)>> {
        let s = self.db.symbol(self.id);
        if s.kind != Kind::Method || s.has_flag("abstract") || s.has_flag("native") {
            return Ok(None);
        }
        let Some(owner) = self.db.owner_type(self.id) else {
            return Ok(None);
        };
        let tree = rivo_syntax::syntax_tree(rivo_syntax::Lang::Java, self.text, self.budget)?;
        let Some(body) = tree
            .root_node()
            .named_descendant_for_byte_range(s.at.start as usize, s.at.end as usize)
            .and_then(|n| n.parent())
            .and_then(|n| n.child_by_field_name("body"))
        else {
            return Ok(None);
        };
        let mut stmts = Vec::new();
        let mut cursor = body.walk();
        for ch in body.named_children(&mut cursor) {
            if !matches!(ch.kind(), "line_comment" | "block_comment") {
                stmts.push(ch);
            }
        }
        if stmts.len() != 1 {
            return Ok(None);
        }
        let stmt = stmts[0];
        let field_name = if s.params.is_empty() && stmt.kind() == "return_statement" {
            stmt.named_child(0)
                .and_then(|e| simple_field_name(e, self.text))
        } else if s.params.len() == 1 && stmt.kind() == "expression_statement" {
            stmt.named_child(0)
                .filter(|e| e.kind() == "assignment_expression")
                .and_then(|a| {
                    let rhs = a.child_by_field_name("right")?;
                    if rhs.kind() == "identifier"
                        && &self.text[rhs.byte_range()] == s.params[0].name.as_str()
                    {
                        a.child_by_field_name("left")
                            .and_then(|l| simple_field_name(l, self.text))
                    } else {
                        None
                    }
                })
        } else {
            None
        };
        let Some(field_name) = field_name else {
            return Ok(None);
        };
        let unit = self.db.unit(self.id.file);
        for (idx, sym) in unit.symbols.iter().enumerate() {
            if matches!(sym.kind, Kind::Field | Kind::Constant)
                && sym.owner == Some(owner.local)
                && sym.name == field_name
            {
                let field_id = SymbolId {
                    file: self.id.file,
                    local: idx as u32,
                };
                if let Some(raw) = crate::documentation::raw(self.text, sym.extent.start as usize) {
                    let parsed = Comment::parse(&raw);
                    if !parsed.text.trim().is_empty() {
                        let owner_fqn = self.db.fqn(owner);
                        let target = format!("{owner_fqn}#{}", self.db.symbol(field_id).name);
                        return Ok(Some((field_name.to_owned(), target, parsed.text)));
                    }
                }
                break;
            }
        }
        Ok(None)
    }

    /// Collect resolved FQNs of external (non-workspace) supertypes reachable from `owner`.
    fn external_parent_fqns(&self, owner: SymbolId) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen_ws = BTreeSet::new();
        let mut seen_ext = BTreeSet::new();
        let mut stack = vec![owner];
        while let Some(ty_id) = stack.pop() {
            if !seen_ws.insert(ty_id) || seen_ws.len() > 64 {
                continue;
            }
            for parent in &self.db.symbol(ty_id).parents {
                let raw = parent.split('<').next().unwrap_or(parent).trim();
                let Some(fqn) = self.target(ty_id, raw) else {
                    continue;
                };
                let ws_matches = self.db.types_named(&fqn);
                if ws_matches.is_empty() {
                    if seen_ext.insert(fqn.clone()) {
                        out.push(fqn);
                    }
                } else {
                    for &next in ws_matches {
                        stack.push(next);
                    }
                }
            }
        }
        // Implicit `java.lang.Object` superclass for non-interface types.
        if self.db.symbol(owner).kind != Kind::Interface
            && seen_ext.insert("java.lang.Object".to_owned())
        {
            out.push("java.lang.Object".to_owned());
        }
        out
    }

    fn method_target(&self, id: SymbolId, class: &str) -> String {
        let symbol = self.db.symbol(id);
        let types = symbol
            .params
            .iter()
            .map(|p| self.qualified(id, &p.ty))
            .collect::<Vec<_>>()
            .join(", ");
        format!("{class}#{}({types})", symbol.name)
    }
}

fn simple_field_name<'a>(mut expr: tree_sitter::Node<'a>, text: &'a str) -> Option<&'a str> {
    while expr.kind() == "parenthesized_expression" {
        expr = expr.named_child(0)?;
    }
    match expr.kind() {
        "identifier" => Some(&text[expr.byte_range()]),
        "field_access" => {
            if expr
                .child_by_field_name("object")
                .is_some_and(|o| o.kind() == "this")
            {
                expr.child_by_field_name("field")
                    .map(|f| &text[f.byte_range()])
            } else {
                None
            }
        }
        _ => None,
    }
}
