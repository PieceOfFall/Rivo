//! Unified diffs carry both original and new coordinates. Verify the ranges
//! and newline declarations before looking at a file or creating an edit.
use super::{Body, Hunk, Input, MAX_OPS, Operation, hunks::Position};
use crate::{Budget, Project};
use anyhow::{Context, Result, ensure};

const NO_EOL: &str = "\\ No newline at end of file";
const HEADERS: &[&str] = &[
    "diff --git ",
    "index ",
    "new file mode ",
    "deleted file mode ",
    "similarity index ",
    "rename from ",
    "rename to ",
];

pub(super) fn parse<'a>(
    p: &Project,
    mut stream: Input<'a>,
    budget: &Budget,
) -> Result<Vec<Operation<'a>>> {
    let mut ops = Vec::new();
    while let Some(header) = stream.next() {
        budget.check()?;
        if header.is_empty() || HEADERS.iter().any(|prefix| header.starts_with(prefix)) {
            continue;
        }
        ensure!(ops.len() < MAX_OPS, "Patch batch is too large");
        let old = parse_path(header, "--- ")?;
        let new = parse_path(stream.next().context("Missing destination")?, "+++ ")?;
        let from = old.as_ref().map(|s| p.relative(s)).transpose()?;
        let to = new.as_ref().map(|s| p.relative(s)).transpose()?;
        ensure!(from.is_some() || to.is_some(), "Missing both paths");
        let mut hunks = Vec::new();
        let (mut last_old, mut last_new) = (0, 0);
        while let Some(range) = stream.next_if(|s| s.starts_with("@@ ")) {
            budget.check()?;
            let mut tokens = range.split_whitespace().skip(1);
            let (old_at, old_n) = coordinates(tokens.next(), '-')?;
            let (new_at, new_n) = coordinates(tokens.next(), '+')?;
            ensure!(tokens.next() == Some("@@"), "Invalid unified hunk header");
            ensure!(
                old_at >= last_old && new_at >= last_new && old_at - last_old == new_at - last_new,
                "Inconsistent or overlapping unified patch ranges"
            );
            last_old = old_at.checked_add(old_n).context("Invalid hunk size")?;
            last_new = new_at.checked_add(new_n).context("Invalid hunk size")?;
            let mut pos = Position {
                at: new_at,
                old_terminated: true,
                new_terminated: true,
            };
            let mut hunk = Hunk::default();
            while hunk.old.len() < old_n || hunk.new.len() < new_n {
                let row = stream.next().context("Truncated diff")?;
                hunk.add_row(row)?;
                if stream.next_if_eq(&NO_EOL).is_some() {
                    if !row.starts_with('+') {
                        pos.old_terminated = false;
                    }
                    if !row.starts_with('-') {
                        pos.new_terminated = false;
                    }
                }
            }
            ensure!(
                hunk.old.len() == old_n && hunk.new.len() == new_n,
                "Incorrect unified hunk counts"
            );
            hunk.position = Some(pos);
            hunks.push(hunk);
        }
        ensure!(!hunks.is_empty(), "Unified patch lacks hunks");
        ops.push(Operation {
            from,
            to,
            body: Body::Edit(hunks),
        });
    }
    ensure!(!ops.is_empty(), "No patch operations");
    Ok(ops)
}
fn coordinates(token: Option<&str>, prefix: char) -> Result<(usize, usize)> {
    let raw = token
        .and_then(|s| s.strip_prefix(prefix))
        .context("Invalid unified range")?;
    let (number, count) = raw.split_once(',').unwrap_or((raw, "1"));
    let number: usize = number.parse()?;
    let count: usize = count.parse()?;
    Ok((
        if count == 0 {
            number
        } else {
            number.checked_sub(1).context("Line zero")?
        },
        count,
    ))
}
fn parse_path(header: &str, prefix: &str) -> Result<Option<String>> {
    let value = header
        .strip_prefix(prefix)
        .context("Expected a unified diff header")?
        .split('\t')
        .next()
        .unwrap()
        .trim();
    if value == "/dev/null" {
        return Ok(None);
    }
    let expected = if prefix == "--- " { "a/" } else { "b/" };
    let path = value.strip_prefix(expected).unwrap_or(value);
    ensure!(
        !path.is_empty() && !path.starts_with('"'),
        "Missing or quoted patch path"
    );
    Ok(Some(path.into()))
}
