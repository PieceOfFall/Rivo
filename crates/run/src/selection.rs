//! Resolve an editor-like source position without opening an editor. A
//! method is more specific than its test class. A second top-level class
//! never inherits a runnable entry from an unrelated class in the same file.
use crate::{Configuration, PointStyle, Target, configurations, is_test, run_points};
use anyhow::{Context, Result, bail, ensure};
use rivo_core::{Budget, Lines, Position, Project, slash};
use rivo_java::Index;
use rivo_syntax::Lang;

pub(super) fn named(
    project: &Project,
    index: &Index,
    name: &str,
    budget: &Budget,
) -> Result<Configuration> {
    let mut configs = configurations(project, budget)?;
    if !configs.iter().any(|cfg| cfg.name == name)
        && let Ok(db) = index.snapshot(budget)
    {
        for sb in crate::spring_boot_configurations(project, &db, budget)? {
            if !configs.iter().any(|cfg| cfg.name == sb.name) {
                configs.push(sb);
            }
        }
    }
    let mut found = configs.into_iter().filter(|cfg| cfg.name == name);
    let cfg = found
        .next()
        .with_context(|| format!("Run configuration with name '{name}' not found."))?;
    ensure!(
        found.next().is_none(),
        "Multiple configurations named '{name}'"
    );
    Ok(cfg)
}

pub(super) fn at_line(
    project: &Project,
    index: &Index,
    file: &str,
    line: i64,
    budget: &Budget,
) -> Result<Configuration> {
    ensure!(line >= 1, "Line number must be >= 1, got: {line}");
    let path = slash(&project.resolve_uri(file)?);
    project.require_file(&path)?;
    let db = index.snapshot_for([path.as_str()], budget)?;
    let src = if Lang::for_path(&path).is_some() {
        let n = db.file(&path)?;
        db.files[n as usize].checked_text(project)?
    } else {
        project.text(&path)?
    };
    let lines = Lines::new(&src);
    let count = lines.line_count();
    ensure!(
        line as u64 <= count as u64,
        "Line {line} is out of range (file has {count} lines)"
    );
    let pos = line as usize;
    let begin = lines.offset(Position {
        line: pos,
        column: 1,
    })?;
    ensure!(begin < src.len(), "No code element found at {file}:{line}");
    let mut actions = run_points(project, &db, &path, PointStyle::Idea, budget)?;
    if let Some(index) = actions.iter().position(|p| p.line as i64 == line) {
        return Ok(actions.swap_remove(index).configuration);
    }
    if !actions.is_empty() {
        let unit = db.unit(db.file(&path)?);
        let current = lines.line(pos)?;
        let byte = (begin + current.len() - current.trim_start().len()) as u32;
        let scope = unit
            .symbols
            .iter()
            .filter(|s| s.extent.contains(&byte) && (s.kind.is_type() || is_test(s)))
            .min_by_key(|s| s.extent.len());
        if let Some(index) = match scope {
            Some(owner) => actions.iter().position(|p| p.line == owner.at.line),
            None => actions
                .iter()
                .position(|p| matches!(p.configuration.target, Target::Main(_))),
        } {
            return Ok(actions.swap_remove(index).configuration);
        }
    }
    bail!(
        "No run configuration could be created from {file}:{line}. Use get_run_configurations with filePath to find valid run locations."
    )
}
