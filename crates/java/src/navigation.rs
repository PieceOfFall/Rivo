//! Source-backed documentation and protocol-neutral declaration data.
mod java_doc;

use crate::{Definition, RefId, Snapshot};
use anyhow::{Result, ensure};
use rivo_core::Project;
use serde_json::{Value, json};

impl Snapshot {
    pub fn describe_definition(&self, d: Definition) -> Value {
        let mut item = self.describe(d.symbol);
        if let Some(i) = d.parameter {
            let at = self.definition_span(d);
            let p = &self.symbol(d.symbol).params[i as usize];
            item["column"] = at.column.into();
            item["line"] = at.line.into();
            item["type"] = p.ty.clone().into();
            item["kind"] = "Parameter".into();
            item["name"] = p.name.clone().into();
        }
        item
    }

    pub fn reference_position(&self, id: RefId) -> Value {
        let r = self.reference(id);
        let mut pos = self.position(id.file, r.at, &r.name);
        if let Some(owner) = r.owner() {
            pos["enclosingSymbol"] = self.unit(id.file).signature(owner as usize).into();
        }
        pos["kind"] = json!(r.kind);
        pos
    }

    pub fn symbol_info(
        &self,
        project: &Project,
        d: Definition,
        extra_lines: usize,
    ) -> Result<Value> {
        let source = &self.files[d.symbol.file as usize];
        let text = source.checked_text(project)?;
        self.symbol_info_from(&text, d, extra_lines)
    }
    pub fn symbol_info_from(&self, text: &str, d: Definition, extra_lines: usize) -> Result<Value> {
        let source = &self.files[d.symbol.file as usize];
        ensure!(
            blake3::hash(text.as_bytes()).as_bytes() == &source.unit.hash,
            "Declaration source has changed"
        );
        let symbol = self.symbol(d.symbol);
        let span = self.definition_span(d);
        let name = self.definition_name(d);
        let start = if d.parameter.is_some() {
            span.start
        } else {
            symbol.extent.start.min(span.start)
        } as usize;
        let (offset, doc) = if source.unit.lang == rivo_syntax::Lang::Java {
            let level = self.release(d.symbol.file);
            let offset = rivo_syntax::javadoc::attached_range(&source.unit, text, start, level)
                .map_or(start, |range| range.start);
            let doc = rivo_syntax::javadoc::attached(&source.unit, text, start, level)
                .unwrap_or_default();
            (offset, doc)
        } else {
            doc_comment(text, start)
        };
        let begin = text[..offset].rfind('\n').map_or(0, |n| n + 1);
        let end = text[span.end as usize..]
            .match_indices('\n')
            .nth(extra_lines)
            .map_or(text.len(), |(i, _)| span.end as usize + i);
        ensure!(
            end - begin <= 1024 * 1024,
            "Declaration snippet exceeds 1 MiB"
        );
        let snippet = text[begin..end]
            .trim_end_matches('\r')
            .replace("\r\n", "\n");
        let mut markdown = String::new();
        if let Some(owner) = self.owner_type(d.symbol) {
            let owner = self.fqn(owner);
            markdown.push_str(&format!("[\u{60}{owner}\u{60}](psi_element://{owner})\n"));
        }
        let ty = if let Some(i) = d.parameter {
            &symbol.params[i as usize].ty
        } else {
            &symbol.ty
        };
        if !ty.is_empty() {
            markdown.push_str(ty);
            markdown.push('\u{a0}');
        }
        markdown.push_str(name);
        if d.parameter.is_none() && symbol.kind.callable() {
            markdown.push('(');
            markdown.push_str(
                &symbol
                    .params
                    .iter()
                    .map(|p| format!("{} {}", p.ty, p.name))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            markdown.push(')');
        }
        if !doc.is_empty() {
            markdown.push('\n');
            markdown.push_str(&doc);
        }
        Ok(
            json!({"symbolInfo":{
                "name":name,
                "declarationText":format!("<…>\n{snippet}\n<…>"),
                "declarationFile":source.path,
                "declarationLine":span.line,
                "language":source.unit.lang
            }, "documentation":markdown}),
        )
    }
}

pub(crate) fn doc_comment(src: &str, offset: usize) -> (usize, String) {
    let head = src[..offset].trim_end();
    if let Some(body) = head.strip_suffix("*/")
        && let Some(start) = body.rfind("/*")
        && let Some(text) = body[start..].strip_prefix("/**")
    {
        let mut in_pre = false;
        let mut out_lines = Vec::new();
        for l in text.lines() {
            let after_star = l.trim_start().strip_prefix('*').unwrap_or(l);
            let lower = after_star.to_ascii_lowercase();
            let had_pre = in_pre;
            if let Some(open) = lower.rfind("<pre>") {
                let close = lower.rfind("</pre>");
                in_pre = close.is_none_or(|c| c < open);
            } else if lower.contains("</pre>") {
                in_pre = false;
            }
            if had_pre && in_pre {
                out_lines.push(after_star.trim_end_matches('\r'));
            } else {
                out_lines.push(after_star.trim());
            }
        }
        let lines = out_lines.join("\n");
        return (start, lines.trim().to_owned());
    }
    if head
        .lines()
        .next_back()
        .is_some_and(|s| s.trim_start().starts_with("///"))
    {
        let mut lines = Vec::new();
        let mut start = head.len();
        for line in head.split_inclusive('\n').rev() {
            let Some(content) = line.trim().strip_prefix("///") else {
                break;
            };
            start -= line.len();
            lines.push(content.trim_start());
        }
        lines.reverse();
        return (start, lines.join("\n"));
    }
    (offset, String::new())
}
