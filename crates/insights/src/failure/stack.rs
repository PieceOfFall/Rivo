use super::source::{self, Location};
use anyhow::Result;
use regex::Regex;
use rivo_core::Budget;
use rivo_java::Snapshot;
use serde_json::{Value, json};
use std::sync::LazyLock;

static HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"^(?:Exception in thread "[^"]*" |Caused by:\s*)?((?:[\w$]+\.)*[\w$]*(?:Exception|Error|Throwable|Failure))(?::|$)"#).unwrap()
});
static FRAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^at\s+(?:[\w.$/@-]+/)?([\w.$]+)\.([\w$<>-]+)\(([^/:()\\]+\.(?:java|kt)):(\d+)\)")
        .unwrap()
});

#[derive(Default)]
struct Cause<'a> {
    name: Option<&'a str>,
    frames: Vec<Location>,
}

pub(super) fn analyze(
    db: &Snapshot,
    text: &str,
    limit: usize,
    budget: &Budget,
) -> Result<Option<Value>> {
    let mut chain = vec![Cause::default()];
    let mut ignored_indent = None;
    let mut external = 0;
    let mut total = 0;
    let mut truncated = false;
    for raw in text.lines() {
        budget.check()?;
        let line = raw
            .trim()
            .strip_prefix("[ERROR] ")
            .unwrap_or(raw.trim())
            .trim_start();
        if line.len() > 8192 {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if line.starts_with("Suppressed:") {
            ignored_indent = Some(indent);
            continue;
        }
        if let Some(skip) = ignored_indent {
            if indent >= skip || !line.starts_with("Caused by:") {
                continue;
            }
            ignored_indent = None;
        }
        if let Some(c) = HEADER.captures(line) {
            if !line.starts_with("Caused by:") && chain[0].name.is_some() {
                break;
            }
            if chain.len() >= 64 {
                truncated = true;
                break;
            }
            if chain[0].name.is_some() || !chain[0].frames.is_empty() {
                chain.push(Cause::default());
            }
            chain.last_mut().unwrap().name =
                c.get(1).map(|m| m.as_str()).filter(|s| s.len() <= 512);
            continue;
        }
        if !line.starts_with("at ") {
            continue;
        }
        total += 1;
        if total > 512 {
            truncated = true;
            break;
        }
        let Some(frame) = FRAME
            .captures(line)
            .and_then(|m| source::frame(db, &m[1], &m[2], &m[3], m[4].parse().ok()?))
        else {
            external += 1;
            continue;
        };
        chain.last_mut().unwrap().frames.push(frame);
    }
    if chain[0].name.is_none() && chain[0].frames.is_empty() {
        return Ok(None);
    }
    let frames = chain
        .iter()
        .rev()
        .flat_map(|c| &c.frames)
        .collect::<Vec<_>>();
    let exceptions = chain.iter().filter_map(|c| c.name).collect::<Vec<_>>();
    Ok(Some(
        json!({"kind":"exception","exception":exceptions.last(),"causes":exceptions,
        "primary":frames.first(),"frames":frames.iter().take(limit).collect::<Vec<_>>(),
        "externalFrames":external,"truncated":truncated || frames.len()>limit}),
    ))
}
