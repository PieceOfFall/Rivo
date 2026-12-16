//! The line-oriented patch format and IDEA's optional paired @@ blocks.
use super::{Body, END, Hunk, Input, MAX_OPS, Operation, Policy};
use crate::{Budget, Project};
use anyhow::{Result, bail, ensure};

const ADD: &str = "*** Add File: ";
const DEL: &str = "*** Delete File: ";
const UPDATE: &str = "*** Update File: ";
const MOVE: &str = "*** Move to: ";
const EOF: &str = "*** End of File";

pub(super) fn parse<'a>(
    project: &Project,
    mut stream: Input<'a>,
    policy: Policy,
    budget: &Budget,
) -> Result<Vec<Operation<'a>>> {
    let mut ops = Vec::new();
    while let Some(header) = stream.next() {
        budget.check()?;
        if header.is_empty() {
            continue;
        }
        if header == END {
            ensure!(
                policy == Policy::Idea || stream.all(|s| s.trim().is_empty()),
                "Unexpected text after end marker"
            );
            ensure!(!ops.is_empty(), "patch did not contain any operations");
            return Ok(ops);
        }
        ensure!(ops.len() < MAX_OPS, "Patch batch is too large");
        let operation = if let Some(target) = header.strip_prefix(ADD) {
            let to = project.relative(target.trim())?;
            let mut text = String::new();
            while let Some(row) = stream.next_if(|s| !s.starts_with("*** ")) {
                ensure!(row.starts_with('+'), "Add File lines must start with +");
                text.push_str(&row[1..]);
                text.push('\n');
            }
            Operation {
                from: None,
                to: Some(to),
                body: Body::Add(text),
            }
        } else if let Some(target) = header.strip_prefix(DEL) {
            let from = project.relative(target.trim())?;
            Operation {
                from: Some(from),
                to: None,
                body: Body::Delete,
            }
        } else if let Some(target) = header.strip_prefix(UPDATE) {
            let from = project.relative(target.trim())?;
            let to = stream
                .next_if(|s| s.starts_with(MOVE))
                .map(|s| project.relative(s[MOVE.len()..].trim()))
                .transpose()?
                .unwrap_or_else(|| from.clone());
            let hunks = updates(&mut stream, policy, budget)?;
            ensure!(
                !hunks.is_empty() || (policy == Policy::Checked && from != to),
                "Update File requires at least one hunk"
            );
            Operation {
                from: Some(from),
                to: Some(to),
                body: Body::Edit(hunks),
            }
        } else {
            bail!("Unexpected patch line: {header}")
        };
        ops.push(operation);
    }
    bail!("patch must include *** End Patch")
}

fn updates<'a>(stream: &mut Input<'a>, policy: Policy, budget: &Budget) -> Result<Vec<Hunk<'a>>> {
    let mut hunks = Vec::new();
    let mut anchors = Vec::new();
    while stream.peek().is_some_and(|s| !s.starts_with("*** ")) {
        budget.check()?;
        let header = stream.next_if(|s| s.starts_with("@@"));
        if let Some(anchor) = header.map(|s| s[2..].trim()).filter(|s| !s.is_empty()) {
            let numbered = policy == Policy::Idea
                && anchor.starts_with('-')
                && anchor.contains(" +")
                && anchor.contains(" @@");
            if !numbered {
                anchors.push(anchor);
            }
            if stream.peek().is_some_and(|s| s.starts_with("@@")) {
                continue;
            }
        }
        let mut hunk = Hunk {
            anchors: std::mem::take(&mut anchors),
            ..Default::default()
        };
        let pair = policy == Policy::Idea
            && header == Some("@@")
            && stream.peek().is_some_and(|line| {
                !line.is_empty()
                    && !line.starts_with([' ', '-', '+'])
                    && !line.starts_with("*** ")
                    && !line.starts_with("@@")
            });
        if pair {
            while let Some(row) = stream.next_if(is_data) {
                hunk.old.push(row)
            }
            ensure!(
                stream.next_if_eq(&"@@").is_some(),
                "Strict @@ pair hunk requires second @@ delimiter"
            );
            while let Some(row) = stream.next_if(is_data) {
                hunk.new.push(row)
            }
        } else {
            while let Some(row) = stream.next_if(is_data) {
                hunk.add_row(row)?;
            }
        }
        hunk.eof = stream.next_if_eq(&EOF).is_some();
        ensure!(
            !hunk.old.is_empty() || !hunk.new.is_empty(),
            "Empty hunk in Update File"
        );
        hunks.push(hunk);
    }
    ensure!(anchors.is_empty(), "Empty hunk in Update File");
    Ok(hunks)
}

fn is_data(line: &&str) -> bool {
    !line.starts_with("*** ") && !line.starts_with("@@")
}
