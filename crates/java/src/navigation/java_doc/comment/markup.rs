//! Inline Java tags produce text or markup in JavaDocInfoGenerator.
//! Parse only the HTML portions, then apply the MCP Markdown conversion.
mod entities;
mod html;
mod markdown;
mod snippet;

use super::{Doc, format_link_tag};
use anyhow::{Result, ensure};
use markdown::Markdown;
use rivo_syntax::javadoc::inline_tags;
use std::borrow::Cow;

fn dedent(value: &str) -> String {
    let indent = value
        .lines()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.len() - s.trim_start_matches([' ', '\t']).len())
        .min()
        .unwrap_or_default();
    value
        .lines()
        .map(|s| {
            if s.trim().is_empty() {
                ""
            } else {
                &s[indent..]
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

fn html(out: &mut Markdown, text: &str, d: &Doc<'_>) -> Result<()> {
    // The generator consumes the whole final data token of a highlighted
    // block. An intervening inline tag starts a separate data token.
    for (open, close) in [
        ("<blockquote><pre>", "</pre></blockquote>"),
        ("<pre><code>", "</code></pre>"),
    ] {
        if let Some((before, rest)) = text.split_once(open)
            && let Some((code, _)) = rest.split_once(close)
            && (open == "<pre><code>" || !code.contains('<'))
        {
            out.html_in(before, Some(d))?;
            out.code_block(&dedent(&entities::decode(code)));
            return out.check();
        }
    }
    out.html_in(text, Some(d))
}

fn index_label(value: &str) -> &str {
    if let Some(quoted) = value.strip_prefix('"')
        && let Some((label, _)) = quoted.split_once('"')
    {
        return label;
    }
    value.split_whitespace().next().unwrap_or_default()
}

pub(super) fn label(value: &str) -> Result<String> {
    let mut out = Markdown::default();
    out.html(value)?;
    Ok(out.finish()?.trim().to_owned())
}

pub(super) fn paragraph<'a>(
    values: impl IntoIterator<Item = &'a str>,
    d: &Doc<'_>,
) -> Result<String> {
    let mut out = Markdown::paragraph_cell();
    for (i, value) in values.into_iter().enumerate() {
        if i != 0 {
            out.literal(", ");
        }
        generate(value, d, &mut out, 0)?;
    }
    out.finish()
}

pub(super) fn parameter(name: &str, raw: &str, d: &Doc<'_>) -> Result<String> {
    let mut out = Markdown::default();
    out.inline(&format!("`{name}`"));
    if !raw.trim().is_empty() {
        out.literal(" – ");
        generate(raw, d, &mut out, 0)?;
    }
    out.finish()
}

pub(super) fn render(raw: &str, d: &Doc<'_>) -> Result<String> {
    let mut out = Markdown::default();
    generate(raw, d, &mut out, 0)?;
    out.finish()
}

fn following_text(text: &str, after_code: bool) -> &str {
    if after_code && text.trim_start().starts_with("</pre>") {
        text.trim_start()
    } else {
        text
    }
}

fn generate(raw: &str, d: &Doc<'_>, out: &mut Markdown, depth: u8) -> Result<()> {
    d.budget.check()?;
    ensure!(depth < 32, "Javadoc inline tag nesting exceeds limit");
    ensure!(raw.len() <= 1_048_576, "Javadoc exceeds 1 MiB");
    let mut pos = 0;
    let mut after_code = false;
    for (i, tag) in inline_tags(raw).enumerate() {
        if i % 64 == 0 {
            d.budget.check()?;
        }
        let before = &raw[pos..tag.start];
        html(out, following_text(before, after_code), d)?;
        after_code = false;
        pos = tag.end;
        let value = tag.body.trim();
        match tag.name {
            "code" if out.in_pre() => {
                out.code_block(&dedent(tag.body));
                after_code = true;
            }
            "code" | "systemProperty" => {
                let code = if value.contains('\n') {
                    Cow::Owned(value.replace('\n', ""))
                } else {
                    Cow::Borrowed(value)
                };
                out.code(&code);
            }
            "link" | "linkplain" => {
                let link = format_link_tag(value, tag.name == "linkplain", d)?;
                out.inline(&link);
            }
            "literal" => out.literal(if out.in_pre() {
                tag.body
            } else {
                tag.body.trim_start()
            }),
            "summary" => out.html_in(tag.body.trim_start(), Some(d))?,
            "snippet" => snippet::render(d, tag, &raw[tag.start..tag.end], out)?,
            "index" => out.literal(index_label(value)),
            "return" => {
                out.literal("Returns ");
                generate(tag.body.trim_start(), d, out, depth + 1)?;
                out.literal(".");
            }
            "inheritDoc" => {}
            "docRoot" => {
                out.literal(&vec![".."; d.db.unit(d.id.file).package.split('.').count()].join("/"))
            }
            "value" => match super::links::value::render(d, value)? {
                Some(rendered) => out.inline(&rendered),
                None => out.literal(&raw[tag.start..tag.end]),
            },
            _ => out.html(&raw[tag.start + 1..tag.end - usize::from(tag.closed)])?,
        }
        out.check()?;
    }
    let tail = &raw[pos..];
    html(out, following_text(tail, after_code), d)
}
