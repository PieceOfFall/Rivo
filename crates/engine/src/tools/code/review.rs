//! Recreate a plan from fresh source on every request. All reviewed edits use
//! the same read-only preview, stale-plan check and transaction boundary.
use super::Invocation;
use anyhow::{Context, Result};
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use rivo_refactor::Plan;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub(super) fn run<R: DeserializeOwned>(
    i: Invocation,
    preview: &str,
    plan: fn(&Project, &Snapshot, &R, &Budget) -> Result<Plan>,
) -> Result<Value> {
    let expected = i
        .args
        .get("planId")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let request: R = serde_json::from_value(i.args)?;
    let project = &i.workspace.project;
    let db = i.workspace.index.refresh(&i.budget)?;
    let mut plan = plan(project, &db, &request, &i.budget)?;
    if plan.result["ok"] != true {
        return Ok(plan.result);
    }
    if i.name == preview {
        plan.result["diff"] = plan.diff(&i.budget)?.into();
        return Ok(plan.result);
    }
    let expected = expected.context("Missing planId")?;
    if plan.result["planId"].as_str() != Some(expected.as_str()) {
        return Ok(json!({"ok":false,"applied":false,"error":{
            "kind":"stale_plan","hint":format!("The project or request changed. Review a fresh {preview} result.")
        }}));
    }
    let result = plan.apply(project, &i.budget)?;
    if result["applied"] == true {
        i.workspace.index.rescan();
    }
    Ok(result)
}
