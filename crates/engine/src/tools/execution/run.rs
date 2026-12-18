use super::{Invocation, Registry};
use crate::schema::{Access, Tool, boolean, int, string, tool};
use anyhow::{Result, ensure};
use rivo_core::{Budget, slash};
use rivo_project::ProjectModel;
use rivo_run::RunRequest;
use serde_json::{Value, json};
use std::time::Duration;

pub(super) fn launch_fields(t: Tool) -> Tool {
    t.opt(
        "configurationName",
        string(),
        "Name of an existing run configuration.",
    )
    .opt(
        "filePath",
        string(),
        "Project-relative source file for a temporary run.",
    )
    .opt("line", int(), "1-based line of a run point.")
    .opt(
        "programArguments",
        string(),
        "One-time command line arguments.",
    )
    .opt(
        "workingDirectory",
        string(),
        "One-time working directory inside the project.",
    )
    .opt(
        "envs",
        json!({"type":"object","additionalProperties":string()}),
        "One-time environment overrides.",
    )
}

pub(super) fn register(registry: &mut Registry) {
    registry.blocking(
        tool(
            "get_run_configurations",
            "List existing project launch configurations or runnable locations in a file.",
        )
        .opt(
            "filePath",
            string(),
            "Source file in which to look for executable locations.",
        ),
        configurations,
    );
    registry.asynchronous(launch_fields(tool("execute_run_configuration","Start a named configuration or run a file and line. The wait timeout leaves the process running."))
        .opt("timeout",int(),"Time to wait for the exit code in milliseconds.")
        .opt("waitForExit",boolean(),"Wait for termination by default. Set false for background tasks.")
        .access(Access::Execute),execute);
    registry.asynchronous(
        tool(
            "list_run_sessions",
            "List supervised project processes, log paths, and exit status.",
        )
        .enhanced()
        .access(Access::Execute),
        sessions,
    );
    for (name, desc) in [
        (
            "get_run_output",
            "Get output from an existing run, including long-running background tasks.",
        ),
        (
            "stop_run",
            "Stop the process group created for one specific run.",
        ),
    ] {
        registry.asynchronous(
            tool(name, desc)
                .req(
                    "sessionId",
                    string(),
                    "Identifier returned by list_run_sessions.",
                )
                .enhanced()
                .access(Access::Execute),
            sessions,
        );
    }
}

fn configurations(i: Invocation) -> Result<Value> {
    let p = &i.workspace.project;
    if let Some(file) = i.args["filePath"].as_str() {
        let path = slash(&p.resolve_uri(file)?);
        if file.is_empty() {
            anyhow::bail!("Not a file: {file}");
        }
        let db = i.workspace.index.snapshot_for([path.as_str()], &i.budget)?;
        let style = if i.enhanced {
            rivo_run::PointStyle::Native
        } else {
            rivo_run::PointStyle::Idea
        };
        let points = rivo_run::run_points(p, &db, &path, style, &i.budget)?;
        return Ok(json!({"filePath":if i.enhanced { &path } else {file},"runPoints":points}));
    }
    let mut configs = rivo_run::configurations(p, &i.budget)?;
    let existing: std::collections::BTreeSet<String> =
        configs.iter().map(|c| c.name.clone()).collect();
    if let Ok(db) = i.workspace.index.snapshot(&i.budget) {
        for sb in rivo_run::spring_boot_configurations(p, &db, &i.budget)? {
            if !existing.contains(&sb.name) {
                configs.push(sb);
            }
        }
        configs.sort_by(|a, b| a.name.cmp(&b.name));
    }
    let descriptions = configs
        .iter()
        .map(|c| {
            let mut value = c.descriptor();
            if !i.enhanced && c.kind == "Application" {
                value["description"] = "Java application configuration".into();
                if c.cwd.as_deref().is_none_or(str::is_empty) {
                    value["workingDirectory"] = slash(p.root()).into();
                }
            } else if c.kind == "SpringBootApplicationConfigurationType" {
                value["description"] = "Spring Boot Application".into();
            }
            value
        })
        .collect::<Vec<_>>();
    Ok(json!({"configurations":descriptions}))
}

async fn execute(i: Invocation) -> Result<Value> {
    let request: RunRequest = serde_json::from_value(i.args)?;
    let workspace = i.workspace.clone();
    // The protocol timeout applies to the wait after launch. Give compilation
    // a separate deadline while propagating explicit request cancellation.
    let startup = Budget::new(i.budget.cancel.clone(), Duration::from_secs(300));
    let budget = startup.clone();
    let wait = request.wait_for_exit.unwrap_or(true);
    let timeout = Duration::from_millis(request.timeout.unwrap_or(60_000));
    let (model, cfg) = tokio::task::spawn_blocking(move || {
        let p = &workspace.project;
        let config = request.resolve(p, &workspace.index, &budget)?;
        Ok::<_, anyhow::Error>((ProjectModel::discover(p, &budget)?, config))
    })
    .await??;
    let p = &i.workspace.project;
    let cmd = rivo_run::prepare(p, &model, &cfg, &[], &startup).await.map_err(|error| {
        if !i.enhanced
            && let Some(build) = error.downcast_ref::<rivo_run::LaunchBuildError>()
            && let Some(problem) = build.first_error()
            && let (Some(file),Some(line)) = (problem.file.as_deref(),problem.line)
            && file.ends_with(".java")
        {
            let path = p.root().join(file);
            let detail = problem.detail.as_deref().unwrap_or(&problem.message);
            return anyhow::anyhow!("Execution failed: {}:{line}: java: {detail}\nThe process did not start. The runner did not provide a failure reason.",path.display());
        }
        error
    })?;
    startup.check()?;
    let run = i.workspace.runs.start(p, &cfg.name, cmd)?;
    let status = if wait {
        run.wait(timeout, &startup.cancel).await?
    } else {
        None
    };
    let mut output = run
        .preview(if i.enhanced { 16_384 } else { 10_000 })
        .await?;
    let log = i.enhanced || truncate_output(&mut output) || status.is_none();
    let mut result = json!({"output":output});
    if log {
        result["fullOutputPath"] = json!(run.path);
    }
    if let Some(code) = status {
        result["exitCode"] = code.into();
    }
    Ok(result)
}
async fn sessions(i: Invocation) -> Result<Value> {
    let runs = &i.workspace.runs;
    if i.name == "list_run_sessions" {
        let items:Vec<_>=runs.list().iter().map(|run|json!({"sessionId":run.id,"pid":run.pid,"fullOutputPath":run.path,"exitCode":run.code(),"running":run.code().is_none()})).collect();
        return Ok(json!({"sessions":items}));
    }
    let session = runs.lookup(crate::string(&i.args, "sessionId")?)?;
    if i.name == "stop_run" {
        ensure!(session.code().is_none(), "Session has exited");
        session.stop();
        session
            .wait(Duration::from_secs(3), &i.budget.cancel)
            .await?;
    }
    Ok(
        json!({"sessionId":session.id,"exitCode":session.code(),"running":session.code().is_none(),"output":session.preview(256*1024).await?,"fullOutputPath":session.path}),
    )
}

/// Strict previews switch to a log at exactly 10,000 UTF-16 units.
/// Keep the last Unicode scalar intact if it fits.
fn truncate_output(output: &mut String) -> bool {
    let mut units = 0;
    for (at, ch) in output.char_indices() {
        units += ch.len_utf16();
        if units >= 10_000 {
            let cut = if units == 10_000 {
                at + ch.len_utf8()
            } else {
                at
            };
            output.truncate(cut);
            output.push_str("<truncated>");
            return true;
        }
    }
    false
}
