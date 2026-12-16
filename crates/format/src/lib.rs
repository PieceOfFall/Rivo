//! Source-aware formatting. A whole request produces one checked edit batch.
mod imports;
mod json;
mod layout;
mod spring;
mod style;

use anyhow::{Result, bail, ensure};
use rivo_core::{Budget, Change, Project, slash};
use rivo_syntax::Lang;
use std::{collections::HashSet, time::Duration};
use style::Style;

#[derive(Clone, Copy)]
pub struct Options {
    pub reformat: bool,
    pub optimize: bool,
    pub idea: bool,
}

fn plan(
    p: &Project,
    paths: &[String],
    options: Options,
    budget: &Budget,
) -> Result<(Vec<Change>, Option<spring::Stage>)> {
    let Options {
        reformat,
        optimize,
        idea,
    } = options;
    if idea {
        ensure!(!paths.is_empty(), "files must contain at least one path");
    }
    let stage = if reformat && paths.iter().any(|p| p.ends_with(".java")) {
        spring::Stage::detect(p)?
    } else {
        None
    };
    ensure!(
        !paths.is_empty() && paths.len() <= 1000,
        "Expected 1..1000 files"
    );
    let mut seen = HashSet::new();
    let mut changes = vec![];
    let mut bytes = 0;
    for name in paths {
        budget.check()?;
        let path = p.resolve_uri(name)?;
        if !seen.insert(path.clone()) {
            continue;
        }
        if idea {
            p.require_file(&path)?;
        }
        let old = p.text(&path)?;
        bytes += old.len();
        ensure!(
            bytes <= 64 * 1024 * 1024,
            "Formatting request exceeds 64 MiB"
        );
        // IDEA accepts plain text as an unchanged member of a heterogeneous
        // selection. It has no import table, indentation rules or formatter.
        if idea
            && Lang::for_path(&path).is_none()
            && (!reformat
                || matches!(
                    path.extension().and_then(|v| v.to_str()),
                    Some("txt" | "log")
                ))
        {
            continue;
        }
        let style = Style::load(p, &path, &old)?;
        let mut next = old.clone();
        let mut staged = false;
        if let Some(lang) = Lang::for_path(&path) {
            if optimize {
                next = imports::optimize(lang, &next, idea, budget)?;
            }
            if let Some(stage) = &stage
                && lang == Lang::Java
            {
                std::fs::write(stage.path(changes.len()), &next)?;
                staged = true;
            } else if reformat {
                next = layout::format(lang, &next, &style, budget)?;
            }
        } else if path.extension().is_some_and(|s| s == "json") && reformat {
            next = json::format(&old, &style)?;
        } else {
            bail!("Unsupported formatting target {}", slash(&path));
        }
        if staged || old != next {
            changes.push(Change {
                path,
                before: Some(old),
                after: Some(next),
            });
        }
    }
    Ok((changes, stage))
}

pub async fn apply(
    p: &Project,
    paths: &[String],
    options: Options,
    budget: &Budget,
) -> Result<String> {
    let project = p.clone();
    let files = paths.to_vec();
    let timer = budget.clone();
    let (mut changes, stage) =
        tokio::task::spawn_blocking(move || plan(&project, &files, options, &timer)).await??;
    if let Some(stage) = &stage {
        stage.execute(budget).await?;
    }
    let project = p.clone();
    let timer = budget.clone();
    tokio::task::spawn_blocking(move || {
        if let Some(stage) = stage {
            for (index, change) in changes.iter_mut().enumerate() {
                if Lang::for_path(&change.path) != Some(Lang::Java) {
                    continue;
                }
                timer.check()?;
                let source = change.after.as_deref().expect("staged source");
                let path = stage.path(index);
                ensure!(
                    std::fs::metadata(&path)?.len() <= rivo_core::MAX_FILE_BYTES,
                    "Formatted file exceeds size limit"
                );
                let result = std::fs::read_to_string(path)?;
                let old = rivo_syntax::syntax_tree(Lang::Java, source, &timer)?;
                let new = rivo_syntax::syntax_tree(Lang::Java, &result, &timer)?;
                ensure!(
                    !old.root_node().has_error()
                        && layout::same_tree(
                            old.root_node(),
                            source,
                            new.root_node(),
                            &result,
                            &timer
                        )?,
                    "Spring formatter changed syntax or comments in {}. No changes applied",
                    slash(&change.path)
                );
                change.after = Some(result);
            }
            changes.retain(|c| c.before != c.after);
        }
        let mut result = commit(&project, &changes, &timer)?;
        if options.idea && result.ends_with('\n') {
            result.pop();
        }
        Ok::<_, anyhow::Error>(result)
    })
    .await?
}
fn commit(p: &Project, changes: &[Change], budget: &Budget) -> Result<String> {
    if changes.is_empty() {
        return Ok("ok".into());
    }
    let mut summary = String::new();
    let mut omitted = vec![];
    let mut remaining = 200;
    for change in changes {
        budget.check()?;
        let name = slash(&change.path);
        if remaining == 0 || summary.len() > 1_000_000 {
            omitted.push(name);
            continue;
        }
        let diff = similar::TextDiff::configure()
            .timeout(Duration::from_millis(300).min(budget.remaining()))
            .diff_lines(
                change.before.as_deref().unwrap_or(""),
                change.after.as_deref().unwrap_or(""),
            );
        let content = diff
            .unified_diff()
            .header(&format!("a/{name}"), &format!("b/{name}"))
            .to_string();
        for line in content.split_inclusive('\n') {
            if remaining == 0 || summary.len() + line.len() > 1_000_000 {
                omitted.push(name.clone());
                break;
            }
            summary.push_str(line);
            remaining -= 1;
        }
    }
    if !omitted.is_empty() {
        summary.push_str(&format!(
            "Diff truncated. Omitted changes in {}",
            omitted.join(", ")
        ));
    }
    p.commit(changes, budget)?;
    Ok(summary)
}
