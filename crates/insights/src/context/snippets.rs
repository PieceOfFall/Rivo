use super::Pick;
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Lines, Project};
use rivo_java::Snapshot;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn report(
    p: &Project,
    db: &Snapshot,
    picks: &[Pick],
    max_chars: usize,
    mut truncated: bool,
    ambiguous: usize,
    budget: &Budget,
) -> Result<Value> {
    let mut source = BTreeMap::new();
    let mut bytes = 0;
    let mut snippets = vec![];
    let mut used = 0;
    for pick in picks {
        budget.check()?;
        let remaining = max_chars - used;
        if remaining == 0 {
            truncated = true;
            break;
        }
        let id = pick.id;
        if let std::collections::btree_map::Entry::Vacant(entry) = source.entry(id.file) {
            let file = &db.files[id.file as usize];
            bytes += file.bytes;
            if bytes > 32 * 1024 * 1024 {
                truncated = true;
                break;
            }
            entry.insert(file.checked_text(p)?);
        }
        let text = &source[&id.file];
        let s = db.symbol(id);
        let start = s.extent.start as usize;
        let end = s.extent.end as usize;
        let excerpt = text.get(start..end).context("Invalid declaration extent")?;
        let cut = excerpt
            .char_indices()
            .nth(remaining)
            .map_or(excerpt.len(), |(i, _)| i);
        truncated |= cut < excerpt.len();
        let excerpt = &excerpt[..cut];
        used += excerpt.chars().count();
        let lines = Lines::new(text);
        let from = lines.position(start)?;
        let to = lines.position(start + cut)?;
        snippets.push(
            json!({"symbol":db.signature(id),"filePath":db.path(id.file),
            "startByte":start,"endByte":start+cut,"startLine":from.line,"startColumn":from.column,
            "endLine":to.line,"endColumn":to.column,"text":excerpt,"clipped":start+cut<end,
            "reason":pick.reason,"distance":pick.distance,"via":pick.via.map(|v|db.signature(v))}),
        );
    }
    let out = json!({"snippets":snippets,"maxChars":max_chars,"usedChars":used,
        "truncated":truncated,"ambiguous":ambiguous});
    ensure!(
        serde_json::to_vec(&out)?.len() <= 2 * 1024 * 1024,
        "Reduce the context size"
    );
    Ok(out)
}
