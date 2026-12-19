//! The Java documentation provider obtains inline content from injected
//! ranges and file content from the host's snippet-files directory.
mod directives;
mod java;

use super::{Doc, Markdown};
use anyhow::{Result, ensure};
use rivo_syntax::javadoc::{InlineTag, snippet_file};
use std::borrow::Cow;

pub(super) fn render(
    d: &Doc<'_>,
    tag: InlineTag<'_>,
    original: &str,
    out: &mut Markdown,
) -> Result<()> {
    let mut header = tag.snippet();
    let (mut region, mut lang, mut class, mut file) = (None, None, None, None);
    while let Some((name, value, _)) = header.attribute() {
        let slot = match name {
            "lang" => &mut lang,
            "region" => &mut region,
            "class" => &mut class,
            "file" => &mut file,
            _ => continue,
        };
        slot.get_or_insert(value);
    }
    let (text, java, external) = if let Some((_, body)) = header.body() {
        (
            Cow::Borrowed(body),
            lang.is_none_or(|s| s.eq_ignore_ascii_case("java")),
            false,
        )
    } else if let Some(name) = class.or(file) {
        let relative = if class.is_some() {
            format!("{}.java", name.replace('.', "/"))
        } else {
            name.to_owned()
        };
        let Some(path) = snippet_file(
            d.project,
            d.db.path(d.id.file),
            &relative,
            class.is_some(),
            d.budget,
        )?
        else {
            out.literal(&format!("Snippet not found: {name}"));
            return Ok(());
        };
        let bytes = d.project.bytes(&path, 1_048_576)?;
        let text = String::from_utf8(bytes)?.replace("\r\n", "\n");
        (
            Cow::Owned(text),
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("java")),
            true,
        )
    } else {
        out.literal(original);
        return Ok(());
    };
    let rendered = content(d, &text, java, external, region)?;
    out.code_block(&rendered);
    out.check()
}

fn content(
    d: &Doc<'_>,
    text: &str,
    java: bool,
    external: bool,
    region: Option<&str>,
) -> Result<String> {
    let lines = directives::Lines::parse(d, text, region)?;
    if lines.empty() {
        return Ok(format!("Region not found: {}", region.unwrap_or("null")));
    }
    let Some(ranges) = java.then(|| lines.java_ranges(text)).flatten() else {
        return lines.rendered(d, text);
    };
    let links = java::links(d, text, external)?;
    let mut result = String::new();
    for range in ranges {
        let mut pos = range.start;
        for (&start, (end, label)) in links.range(range.clone()) {
            if start >= pos && *end <= range.end {
                result.push_str(&text[pos..start]);
                result.push_str(label);
                pos = *end;
            }
        }
        result.push_str(&text[pos..range.end]);
        ensure!(result.len() <= 1_048_576, "Snippet exceeds 1 MiB");
    }
    if result.starts_with('\n') {
        result.remove(0);
    }
    Ok(result)
}
