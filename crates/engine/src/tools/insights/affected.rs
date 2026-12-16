use super::{Invocation, Registry, impact};
use crate::{
    number,
    schema::{Access, int, tool},
};
use anyhow::{Result, ensure};
use rivo_insights::impact::Impact;
use rivo_project::ProjectModel;
use rivo_run::affected::{self, Method};
use serde_json::{Value, json};

pub(super) fn register(r: &mut Registry) {
    r.asynchronous(impact::inputs(tool("run_affected_tests",
        "Run selected JVM test methods and verify fresh JUnit XML evidence. Requires a trusted project."))
        .opt("maxTests",int(),"Reject selections larger than this bound. Default 50, maximum 200.")
        .access(Access::Execute),run);
}

async fn run(i: Invocation) -> Result<Value> {
    let selection = impact::analyze(&i).await?;
    execute(&i, &selection).await
}

pub(super) fn check(i: &Invocation, selection: &Impact) -> Result<()> {
    let max = number(&i.args, "maxTests", 50)?;
    ensure!((1..=200).contains(&max), "maxTests must be in 1..=200");
    ensure!(
        !selection.truncated,
        "Impact graph was truncated. Narrow the selection or increase the traversal limits"
    );
    ensure!(
        selection.tests.len() <= max,
        "Test selection exceeds maxTests. Narrow the selection"
    );
    Ok(())
}

pub(super) async fn execute(i: &Invocation, selection: &Impact) -> Result<Value> {
    check(i, selection)?;
    let methods = selection
        .tests
        .iter()
        .map(|test| Method {
            class: test.class_name.clone(),
            method: test.method.clone(),
            file_path: test.file_path.clone(),
            line: test.line,
        })
        .collect::<Vec<_>>();
    let p = i.workspace.project.clone();
    let budget = i.budget.clone();
    let model = tokio::task::spawn_blocking(move || ProjectModel::discover(&p, &budget)).await??;
    let _guard = i
        .workspace
        .affected_runs
        .try_lock()
        .map_err(|_| anyhow::anyhow!("Another test selection is running in this project"))?;
    let result = affected::execute(&i.workspace.project, &model, &methods, &i.budget).await?;
    let mut value = serde_json::to_value(result)?;
    value["warnings"] = json!(selection.warnings);
    value["ambiguousReferences"] = json!(selection.ambiguous);
    value["changedFiles"] = json!(selection.files);
    Ok(value)
}
