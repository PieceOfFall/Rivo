//! Source-linked diagnosis using local evidence. No network or subprocesses.
mod compiler;
pub use compiler::category;
mod source;
mod stack;
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use serde_json::{Value, json};

pub const LIMIT: u64 = 1024 * 1024;

pub fn diagnose(
    p: &Project,
    db: &Snapshot,
    text: &str,
    limit: usize,
    budget: &Budget,
) -> Result<Value> {
    ensure!(
        !text.trim().is_empty() && text.len() as u64 <= LIMIT,
        "Provide 1 byte to 1 MiB of failure output"
    );
    ensure!((1..=200).contains(&limit), "limit must be in 1..=200");
    budget.check()?;
    if let Some(report) = compiler::analyze(p, db, text, limit, budget)? {
        return Ok(report);
    }
    if let Some(report) = stack::analyze(db, text, limit, budget)? {
        return Ok(report);
    }
    let kind = if text.contains("BUILD FAILED") || text.contains("BUILD FAILURE") {
        "build"
    } else {
        "unknown"
    };
    Ok(json!({"kind":kind,"primary":null,"truncated":false}))
}
