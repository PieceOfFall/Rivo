//! Optional JSON specification format for the documented validation alias.
use crate::batch::{Example, examples};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Specification {
    examples: Vec<Expectation>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Expectation {
    id: String,
    project_path: String,
    target_file_path: String,
    positive: bool,
    #[serde(default)]
    expected_lines: BTreeSet<usize>,
    #[serde(default)]
    forbidden_lines: BTreeSet<usize>,
}

pub async fn validate(project: &Project, code: &str, spec: &str, budget: &Budget) -> Result<Value> {
    let path = project.resolve_uri(spec)?;
    let spec: Specification = serde_json::from_slice(&project.bytes(path, 1024 * 1024)?)?;
    let inputs = spec
        .examples
        .iter()
        .map(|item| Example {
            id: item.id.clone(),
            project_path: item.project_path.clone(),
            target_file_path: item.target_file_path.clone(),
        })
        .collect();
    let mut report = examples(project, code, inputs, budget).await?;
    let mut count = 0;
    if let Some(results) = report["results"].as_array_mut() {
        for (example, row) in spec.examples.iter().zip(results) {
            let problems = row["problems"].as_array().unwrap();
            let lines = problems
                .iter()
                .filter_map(|p| p["line"].as_u64().and_then(|n| usize::try_from(n).ok()))
                .collect::<BTreeSet<_>>();
            ensure!(
                !example.expected_lines.contains(&0) && !example.forbidden_lines.contains(&0),
                "Expected 1-based lines"
            );
            let missing = example
                .expected_lines
                .difference(&lines)
                .collect::<Vec<_>>();
            let unexpected = example
                .forbidden_lines
                .intersection(&lines)
                .collect::<Vec<_>>();
            let detected = if example.positive {
                !problems.is_empty()
            } else {
                problems.is_empty() || !example.forbidden_lines.is_empty()
            };
            let ok = detected && missing.is_empty() && unexpected.is_empty();
            row["passed"] = ok.into();
            row["missingLines"] = json!(missing);
            row["forbiddenMatches"] = json!(unexpected);
            count += usize::from(ok);
        }
    }
    report["totalCount"] = spec.examples.len().into();
    report["passedCount"] = count.into();
    report["success"] = (count == spec.examples.len()
        && report["compilation"]["compilationSuccess"] == true)
        .into();
    Ok(report)
}
