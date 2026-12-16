use super::{Invocation, Registry, run::launch_fields};
use crate::schema::{Access, Tool, boolean, int, string, tool};
use anyhow::Result;
use rivo_profiler::Options;
use rivo_project::ProjectModel;
use rivo_run::RunRequest;
use serde_json::Value;

fn report_fields(spec: Tool) -> Tool {
    spec.opt(
        "limit",
        int(),
        "Maximum rows per ranked list, 1 through 50. Default 10.",
    )
    .opt(
        "projectOnly",
        boolean(),
        "Show only methods mapped to a unique project source. Global counters include every event.",
    )
    .opt(
        "timeout",
        int(),
        "Total deadline in milliseconds, including any build. Default 120000.",
    )
    .enhanced()
}

pub(super) fn register(registry: &mut Registry) {
    registry.blocking(report_fields(tool("analyze_flight_recording",
        "Read a local JFR 2.0 or 2.1 file without a JVM. Return CPU samples, allocation events, GC pauses and contention with source locations.")
        .req("filePath",string(),"Recording inside this project.")),read);
    registry.asynchronous(report_fields(launch_fields(tool("profile_run_configuration",
        "Run a trusted JVM application to completion with JFR. Return an aggregated report and discard the private recording.")))
        .access(Access::Execute),run);
}

fn read(i: Invocation) -> Result<Value> {
    let options: Options = serde_json::from_value(i.args.clone())?;
    options.validate()?;
    let file = crate::string(&i.args, "filePath")?;
    let snapshot = i.workspace.index.snapshot(&i.budget)?;
    rivo_profiler::analyze(&i.workspace.project, file, &snapshot, options, &i.budget)
}

async fn run(i: Invocation) -> Result<Value> {
    let options: Options = serde_json::from_value(i.args.clone())?;
    options.validate()?;
    let request: RunRequest = serde_json::from_value(i.args)?;
    let workspace = i.workspace.clone();
    let budget = i.budget.clone();
    let (model, cfg, snapshot) = tokio::task::spawn_blocking(move || {
        let p = &workspace.project;
        let cfg = request.resolve(p, &workspace.index, &budget)?;
        Ok::<_, anyhow::Error>((
            ProjectModel::discover(p, &budget)?,
            cfg,
            workspace.index.snapshot(&budget)?,
        ))
    })
    .await??;
    rivo_profiler::profile(
        &i.workspace.project,
        &model,
        &cfg,
        snapshot,
        options,
        &i.budget,
    )
    .await
}
