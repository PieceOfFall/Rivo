//! Javadoc section parsing and inheritance by parameter slot. A method can
//! change parameter names while retaining its inherited contract.
use super::{Doc, code_link};
use crate::SymbolId;
use anyhow::{Context, Result};
use rivo_syntax::Kind;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Comment {
    pub text: String,
    copied_from: Option<(bool, String, String, String)>,
    params: BTreeMap<String, String>,
    returns: String,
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
        for line in raw.lines().map(str::trim) {
            if let Some(tag) = line.strip_prefix('@') {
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
        if let Some((is_interface, simple, fqn, desc)) = &self.copied_from {
            let heading = if *is_interface {
                "From interface"
            } else {
                "From class"
            };
            let formatted = format_inline(desc.trim(), d);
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
                .join(", ");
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
            text.push_str(&format!("\n| \n{heading}:\n | {content} |"));
            if i == 0 {
                text.push_str("\n| --- | --- |");
            }
        }
        text
    }
}

/// Format inline Javadoc HTML and `{@code}` / `{@link}` / `{@literal}` tags
/// while collapsing soft line breaks inside paragraphs.
fn format_inline(raw: &str, d: &Doc<'_>) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let normalized = raw.replace("\r\n", "\n");
    let mut text = normalized;
    for (from, to) in [
        ("<p>", "\n\n"),
        ("<P>", "\n\n"),
        ("</p>", "\n\n"),
        ("</P>", "\n\n"),
        ("<br>", "\n"),
        ("<br/>", "\n"),
        ("<br />", "\n"),
        ("<BR>", "\n"),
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
    // Fold soft newlines inside each paragraph, keeping explicit paragraph breaks.
    let mut paragraphs = Vec::new();
    for para in text.split("\n\n") {
        let joined = para
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !joined.is_empty() {
            paragraphs.push(expand_inline_tags(&joined, d));
        }
    }
    paragraphs.join("\n\n")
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
        d.db.owner_type(d.id)
            .or_else(|| d.db.symbol(d.id).kind.is_type().then_some(d.id))
            .map(|id| d.db.fqn(id))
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
        return if plain {
            label.to_owned()
        } else {
            format!("\u{60}{label}\u{60}")
        };
    };
    let href = match member_part {
        Some(m) => format!("{fqn}#{m}"),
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
        format_link_tag(data, false, d)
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
        if s.kind != Kind::Method || s.has_flag("private") || s.has_flag("static") {
            return Ok(doc);
        }
        let owner_is_interface = self
            .db
            .owner_type(self.id)
            .is_some_and(|owner| self.db.symbol(owner).kind == Kind::Interface);
        let has_local_desc = !doc.text.trim().is_empty();
        let mut remaining: usize = 1_048_576;
        for (i, &id) in self.db.named(&s.name).iter().enumerate() {
            if i % 64 == 0 {
                self.budget.check()?;
            }
            if doc.bases.len() + doc.overrides.len() >= 32 {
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
            let file = &self.db.files[id.file as usize];
            let src = file.checked_text(self.project)?;
            let comment =
                Comment::parse(&super::super::doc_comment(&src, origin.extent.start as usize).1);
            if !has_local_desc && doc.copied_from.is_none() && !comment.text.trim().is_empty() {
                remaining = remaining
                    .checked_sub(comment.text.len())
                    .context("Inherited Javadoc exceeds 1 MiB")?;
                doc.copied_from = Some((
                    parent.kind == Kind::Interface,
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
                doc.bases.push(entry);
            } else {
                doc.overrides.push(entry);
            }
        }
        Ok(doc)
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
