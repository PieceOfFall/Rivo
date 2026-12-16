//! Stage source text under opaque names. PSI positions are UTF-16 offsets in
//! the exact input document, which can differ from the working tree.
use crate::{compile::Program, runtime::Runtime};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use rivo_core::{Budget, Project, normalized, slash};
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

pub(super) async fn execute(
    runtime: &Runtime,
    program: &Program,
    files: &[Input],
    budget: &Budget,
) -> Result<Vec<Problem>> {
    let classes = program.classes.as_ref().context("Script is not compiled")?;
    let dir = tempfile::tempdir()?;
    let mut manifest = String::new();
    let mut total = 0;
    for (i, file) in files.iter().enumerate() {
        budget.check()?;
        total += file.text.len();
        ensure!(
            total <= 128 * 1024 * 1024 && i < 20_000,
            "Script input limit exceeded"
        );
        manifest.push_str(&format!(
            "{}\t{}\t{}\n",
            file.group,
            u8::from(file.target),
            STANDARD.encode(&file.path)
        ));
        tokio::fs::write(dir.path().join(format!("source-{i}")), &file.text).await?;
    }
    tokio::fs::write(dir.path().join("inputs"), manifest).await?;
    let cmd = runtime.command(
        dir.path(),
        std::slice::from_ref(classes),
        "rivo.bridge.RunInspection",
    )?;
    let response = rivo_process::run(cmd, budget, 8 * 1024 * 1024)
        .await?
        .checked()?;
    let text = String::from_utf8(response)?;
    ensure!(
        text.lines().any(|s| s == "@RIVO-DONE"),
        "Inspection script exited before completing"
    );
    let mut positions = HashMap::new();
    let mut problems = vec![];
    for row in text.lines().filter_map(|s| s.strip_prefix("@RIVO\t")) {
        budget.check()?;
        ensure!(problems.len() < 50_000, "Too many inspection results");
        let mut fields = row.split('\t');
        let mut next = || fields.next().context("Incomplete inspection result");
        let file = next()?.parse::<usize>()?;
        let input = files.get(file).context("Unknown inspection target")?;
        let start = next()?.parse::<usize>()?;
        let end = next()?.parse::<usize>()?;
        ensure!(start <= end, "Inverted inspection range");
        let message = String::from_utf8(STANDARD.decode(next()?)?)?;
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
