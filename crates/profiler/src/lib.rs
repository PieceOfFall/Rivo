//! Native, bounded Java Flight Recorder analysis. Offline reads never run a JVM.
mod format;
mod record;
mod report;
pub use record::profile;

use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use serde::Deserialize;
use serde_json::Value;

const MAX_FILE: u64 = 512 << 20;

#[derive(Clone, Copy, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub limit: usize,
    pub project_only: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            limit: 10,
            project_only: false,
        }
    }
}
impl Options {
    pub fn validate(&self) -> Result<()> {
        ensure!((1..=50).contains(&self.limit), "JFR limit must be 1..50");
        Ok(())
    }
}

pub fn analyze(
    project: &Project,
    file: &str,
    snapshot: &Snapshot,
    options: Options,
    budget: &Budget,
) -> Result<Value> {
    options.validate()?;
    budget.check()?;
    let path = project.resolve_uri(file)?;
    let mut input = project.open_regular(&path, MAX_FILE)?;
    let metadata = input.metadata()?;
    let mut report = report::Report::new(snapshot, options);
    format::parse(&mut input, metadata.len(), &mut report, budget)?;
    ensure!(
        metadata.modified().ok() == input.metadata()?.modified().ok(),
        "Recording changed during analysis"
    );
    Ok(report.finish())
}
