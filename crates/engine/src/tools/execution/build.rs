use super::{Invocation, Registry};
use crate::schema::{Access, boolean, int, strings, tool};
use anyhow::Result;
use rivo_project::ProjectModel;
use serde_json::Value;

pub(super) fn register(registry: &mut Registry) {
    registry.asynchronous(
        tool(
            "build_project",
            "Build all modules or compile selected source files and return compiler diagnostics.",
        )
        .opt(
            "rebuild",
            boolean(),
            "Clean and rebuild the entire project. Ignored when filesToRebuild is present.",
        )
        .opt(
            "filesToRebuild",
            strings(),
            "Project-relative source paths for a targeted compilation.",
        )
        .opt("timeout", int(), "Time limit in milliseconds.")
        .access(Access::Execute),
        build,
    );
}
async fn build(i: Invocation) -> Result<Value> {
    let req = serde_json::from_value(i.args)?;
    let p = i.workspace.project.clone();
    let budget = i.budget.clone();
    let model = tokio::task::spawn_blocking(move || ProjectModel::discover(&p, &budget)).await??;
    let report = rivo_toolchain::build(&i.workspace.project, &model, &req, &i.budget).await?;
    let mut wire = serde_json::to_value(&report)?;
    if !i.enhanced {
        for (index, problem) in report.problems.iter().enumerate() {
            let item = &mut wire["problems"][index];
            if let Some(line) = problem.line {
                item["line"] = line.saturating_sub(1).into();
            }
            if let Some(column) = problem.column {
                item["column"] = column.saturating_sub(1).into();
            }
            if problem
                .file
                .as_deref()
                .is_some_and(|name| name.ends_with(".java"))
            {
                item["group"] = "Other Messages".into();
                let detail = problem.detail.as_deref().unwrap_or(&problem.message);
                item["description"] = format!("java: {detail}").into();
            }
        }
    }
    Ok(wire)
}
