//! Stage source text under opaque names. PSI positions are UTF-16 offsets in
//! the exact input document, which can differ from the working tree.
use crate::{compile::Program, runtime::Runtime};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project, normalized, slash};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

pub(super) struct Input {
    pub group: usize,
    pub path: String,
    pub text: String,
    pub target: bool,
}
impl Input {
    pub fn load(
        p: &Project,
        group: usize,
        path: &str,
        override_text: Option<&str>,
        target: bool,
    ) -> Result<Self> {
        let relative = p.resolve_uri(path)?;
        ensure!(
            relative
                .extension()
                .is_some_and(|s| matches!(s.to_str(), Some("java" | "kt" | "kts"))),
            "Expected Java or Kotlin source"
        );
        let source = match override_text {
            Some(s) => s.to_owned(),
            None => p.text(&relative)?,
        };
        ensure!(
            source.len() <= rivo_core::MAX_FILE_BYTES as usize,
            "Inspection input too large"
        );
        Ok(Self {
            group,
            path: slash(&relative),
            text: normalized(&source).into_owned(),
            target,
        })
    }
}

struct Positions {
    first: Vec<usize>,
    len: usize,
}
impl Positions {
    fn new(s: &str) -> Self {
        let mut first = vec![0];
        let mut len = 0;
        for line in s.split_inclusive('\n') {
            len += line.encode_utf16().count();
            if line.ends_with('\n') {
                first.push(len);
            }
        }
        Self { first, len }
    }
    fn at(&self, offset: usize) -> Result<(usize, usize)> {
        ensure!(offset <= self.len, "Invalid inspection position");
        let line = self.first.partition_point(|&n| n <= offset);
        Ok((line, offset - self.first[line - 1] + 1))
    }
}

pub(super) struct Problem {
    pub group: usize,
    pub data: Value,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Entry {
    pub group: usize,
    pub path: String,
    pub target: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    pub file: usize,
    pub start: usize,
    pub end: usize,
    pub message: String,
}

pub(super) const MAX_OUTPUT: usize = 8 * 1024 * 1024;
pub(super) const MAX_PROBLEMS: usize = 50_000;

pub(super) async fn execute(
    runtime: &Runtime,
    program: &Program,
    files: &[Input],
    budget: &Budget,
) -> Result<Vec<Problem>> {
    let classes = program.classes.as_ref().context("Script is not compiled")?;
    let dir = tempfile::tempdir()?;
    let mut manifest = Vec::with_capacity(files.len());
    let mut total = 0;
    for (i, file) in files.iter().enumerate() {
        budget.check()?;
        total += file.text.len();
        ensure!(
            total <= 128 * 1024 * 1024 && i < 20_000,
            "Script input limit exceeded"
        );
        manifest.push(Entry {
            group: file.group,
            path: file.path.clone(),
            target: file.target,
        });
        tokio::fs::write(dir.path().join(format!("source-{i}")), &file.text).await?;
    }
    tokio::fs::write(
        dir.path().join("inputs.json"),
        serde_json::to_vec(&manifest)?,
    )
    .await?;
    let mut cmd = runtime.worker(dir.path())?;
    cmd.arg("inspect").arg(classes);
    rivo_process::run(cmd, budget, MAX_OUTPUT)
        .await?
        .checked()?;

    // Script output is arbitrary text. Only read the completed worker report.
    let path = dir.path().join("reports.json");
    let metadata = tokio::fs::symlink_metadata(&path)
        .await
        .context("Inspection script exited before completing")?;
    ensure!(
        metadata.is_file() && metadata.len() <= MAX_OUTPUT as u64,
        "Invalid inspection report"
    );
    let rows: Vec<Report> = serde_json::from_slice(&tokio::fs::read(path).await?)?;
    ensure!(rows.len() <= MAX_PROBLEMS, "Too many inspection results");
    let mut positions = HashMap::new();
    let mut problems = vec![];
    for Report {
        file,
        start,
        end,
        message,
    } in rows
    {
        budget.check()?;
        let input = files.get(file).context("Unknown inspection target")?;
        ensure!(start <= end, "Inverted inspection range");
        let offsets = positions
            .entry(file)
            .or_insert_with(|| Positions::new(&input.text));
        let (line, column) = offsets.at(start)?;
        let (to_line, to_column) = offsets.at(end)?;
        problems.push(Problem {
            group: input.group,
            data: json!({
                "filePath":input.path,"message":message,"line":line,"column":column,
                "endLine":to_line,"endColumn":to_column,"startOffset":start,"endOffset":end
            }),
        });
    }
    Ok(problems)
}
