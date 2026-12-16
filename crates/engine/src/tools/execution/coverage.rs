use super::{Invocation, Registry};
use crate::schema::{Access, boolean, int, string, strings, tool};
use anyhow::Result;
use rivo_core::Budget;
use rivo_coverage::Query;
use rivo_project::ProjectModel;
use rivo_run::RunRequest;
use serde_json::Value;
use std::time::Duration;

pub(super) fn register(registry: &mut Registry) {
    registry.asynchronous(
        tool(
            "coverage_run_configuration",
            "Collect JVM coverage from a saved configuration or runnable source location.",
        )
        .opt(
            "configurationName",
            string(),
            "Exact saved configuration name.",
        )
        .opt(
            "filePath",
            string(),
            "Project-relative runnable source file.",
        )
        .opt("line", int(), "1-based launch line, paired with filePath.")
        .opt(
            "collectHitCounts",
            boolean(),
            "Record exact execution counts instead of line coverage only.",
        )
        .opt(
            "classNames",
            strings(),
            "Fully qualified classes to include.",
        )
        .opt("packageNames", strings(), "Package trees to include.")
        .opt("timeout", int(), "Process-exit timeout in milliseconds.")
        .opt(
            "coverageLoadTimeout",
            int(),
            "Maximum wait before returning a pending result, in milliseconds.",
        )
        .access(Access::Execute),
        run,
    );
    let query = |name, desc| {
        tool(name, desc).req(
            "runId",
            string(),
            "Identifier from coverage_run_configuration.",
        )
    };
    registry.asynchronous(
        query(
            "coverage_get_status",
            "Check whether a saved coverage run has finished loading.",
        ),
        read,
    );
    registry.asynchronous(
        query(
            "coverage_get_file",
            "Get full, partial, and uncovered line ranges in a source file.",
        )
        .req("filePath", string(), "Project-relative source file."),
        read,
    );
    registry.asynchronous(
        query(
            "coverage_get_stats",
            "Get counters for selected files, packages, classes, or the whole run.",
        )
        .opt("filePaths", strings(), "Project-relative source files.")
        .opt("packageNames", strings(), "Recursive package names.")
        .opt("classNames", strings(), "Top-level class names."),
        read,
    );
}

async fn run(i: Invocation) -> Result<Value> {
    let request: RunRequest = serde_json::from_value(i.args.clone())?;
    let options = serde_json::from_value(i.args)?;
    let workspace = i.workspace.clone();
    let startup = Budget::new(i.budget.cancel, Duration::from_secs(300));
    let budget = startup.clone();
    let (model, cfg, snapshot) = tokio::task::spawn_blocking(move || {
        let p = &workspace.project;
        match (
            &request.configuration_name,
            &request.file_path,
            request.line,
        ) {
            (Some(_), None, None) | (None, Some(_), Some(_)) => {}
            (Some(_), _, _) => {
                anyhow::bail!("Pass either configurationName or filePath + line, but not both.")
            }
            _ => anyhow::bail!("Pass either configurationName or filePath + line."),
        }
        let mut cfg = request.resolve(p, &workspace.index, &budget)?;
        if request.file_path.is_some()
            && let rivo_run::Target::Main(ref class) = cfg.target
        {
            cfg.name = class.rsplit('.').next().unwrap_or(class).to_owned();
        }
        Ok::<_, anyhow::Error>((
            ProjectModel::discover(p, &budget)?,
            cfg,
            workspace.index.snapshot(&budget)?,
        ))
    })
    .await??;
    rivo_coverage::run(
        &i.workspace.project,
        &model,
        &cfg,
        &snapshot,
        &i.workspace.runs,
        options,
        &startup,
    )
    .await
}

async fn read(i: Invocation) -> Result<Value> {
    let id = crate::string(&i.args, "runId")?;
    let request = match i.name {
        "coverage_get_file" => Query::File(crate::string(&i.args, "filePath")?),
        "coverage_get_stats" => Query::Stats(serde_json::from_value(i.args.clone())?),
        _ => Query::Status,
    };
    rivo_coverage::query(&i.workspace.project, id, request, &i.budget).await
}
