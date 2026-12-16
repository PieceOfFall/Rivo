//! Javadoc section parsing and inheritance by parameter slot. A method can
//! change parameter names while retaining its inherited contract.
use super::{Doc, code_link};
use crate::SymbolId;
use anyhow::{Context, Result};
use rivo_syntax::Kind;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Comment {
    pub text: String,
    params: BTreeMap<String, String>,
    returns: String,
    other: Vec<(String, String)>,
    bases: Vec<String>,
}

impl Comment {
    pub fn parse(raw: &str) -> Self {
        let mut doc = Self::default();
        let mut section = &mut doc.text;
        for line in raw.lines().map(str::trim) {
            if let Some(tag) = line.strip_prefix('@') {
                let (kind, body) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
                match kind {
                    "param" => {
                        let (name, text) = body
                            .trim_start()
                            .split_once(char::is_whitespace)
                            .unwrap_or((body, ""));
                        section = doc.params.entry(name.to_owned()).or_default();
                        section.push_str(text.trim());
                    }
                    "return" => {
                        section = &mut doc.returns;
                        section.push_str(body.trim());
                    }
                    _ => {
                        doc.other.push((kind.to_owned(), body.trim().to_owned()));
                        section = &mut doc.other.last_mut().unwrap().1;
                    }
                }
            } else {
                if !section.is_empty() {
                    section.push('\n');
                }
                section.push_str(line);
            }
        }
        doc
    }

    pub fn parameter(&self, name: &str) -> Option<String> {
        let text = self.params.get(name)?.trim();
        Some(format!("\u{60}{name}\u{60} – {text}"))
    }

    pub fn render(&self, d: &Doc<'_>) -> String {
        let mut text = String::new();
        if !self.text.trim().is_empty() {
            text.push('\n');
            text.push_str(self.text.trim());
        }
        let mut rows = vec![];
        if !self.bases.is_empty() {
            rows.push((
                "Specified by".to_owned(),
                format!("\n{}\n", self.bases.join("\n")),
            ));
        }
        let params =
            d.db.symbol(d.id)
                .params
                .iter()
                .filter_map(|p| self.parameter(&p.name))
                .collect::<Vec<_>>();
        if !params.is_empty() {
            rows.push(("Params".to_owned(), params.join("\n")));
        }
        if !self.returns.trim().is_empty() {
            rows.push(("Returns".to_owned(), format!("\n{}\n", self.returns.trim())));
        }
        for (name, value) in &self.other {
            let label = match name.as_str() {
                "throws" | "exception" => "Throws",
                "see" => "See Also",
                "since" => "Since",
                "author" => "Author",
                "deprecated" => "Deprecated",
                _ => name,
            };
            rows.push((label.to_owned(), value.clone()));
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
        let mut remaining = 1_048_576;
        for (i, &id) in self.db.named(&s.name).iter().enumerate() {
            if i % 64 == 0 {
                self.budget.check()?;
            }
            if doc.bases.len() >= 32 {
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
            fill(&mut doc.text, &comment.text, &mut remaining)?;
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
            let kind = if parent.kind == Kind::Interface {
                "interface"
            } else {
                "class"
            };
            let target = self.method_target(id, &class);
            doc.bases.push(format!(
                "{} in {kind} {}",
                code_link(&s.name, &target),
                code_link(&parent.name, &class)
            ));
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
            .join(",");
        format!("{class}#{}({types})", symbol.name)
    }
}
