use super::{Invocation, Registry};
use crate::{
    number,
    schema::{Tool, int, string, strings, tool},
};
use anyhow::{Result, ensure};
use rivo_insights::impact::{Impact, Limits, Source, pending};
use serde_json::Value;

pub(super) fn inputs(spec: Tool) -> Tool {
    spec.opt("symbolFqn",string(),"Exact symbol signature. Mutually exclusive with filePaths.")
        .opt("filePaths",strings(),"Changed Java, Kotlin or MyBatis XML files. With neither selector, use pending Git changes.")
        .opt("depth",int(),"Maximum reverse dependency distance. Default 8, maximum 32.")
        .opt("maxNodes",int(),"Maximum declarations to visit. Default 1000, maximum 5000.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced()
}

pub(super) fn register(r: &mut Registry) {
    for (name, desc) in [
        (
            "analyze_impact",
            "Explain which source declarations, modules, tests and HTTP endpoints depend on selected symbols.",
        ),
        (
            "find_affected_tests",
            "Find affected test methods with a shortest source path from a change. Does not run tests.",
        ),
    ] {
        r.asynchronous(
            inputs(tool(name, desc))
                .opt("offset", int(), "Skip matching items.")
                .opt("limit", int(), "Page size from 1 through 500, default 100."),
            report,
        );
    }
}

async fn report(i: Invocation) -> Result<Value> {
    let offset = number(&i.args, "offset", 0)?;
    let limit = number(&i.args, "limit", 100)?;
    let only_tests = i.name == "find_affected_tests";
    analyze(&i).await?.report(only_tests, offset, limit)
}

pub(super) async fn analyze(i: &Invocation) -> Result<Impact> {
    with_snapshot(i).await.map(|(selection, _)| selection)
}

pub(super) async fn with_snapshot(
    i: &Invocation,
) -> Result<(Impact, std::sync::Arc<rivo_java::Snapshot>)> {
    let ws = i.workspace.clone();
    let executing = matches!(i.name, "validate_changes" | "run_affected_tests");
    let budget = i.budget.clone();
    let limits = Limits {
        depth: number(&i.args, "depth", 8)?,
        nodes: number(&i.args, "maxNodes", 1000)?,
    };
    let source = if let Some(query) = i.args["symbolFqn"].as_str() {
        ensure!(
            i.args["filePaths"].is_null(),
            "Specify either symbolFqn or filePaths"
        );
        Source::Symbol(query.to_owned())
    } else if let Some(files) = i.args.get("filePaths") {
        Source::Files(serde_json::from_value(files.clone())?)
    } else {
        Source::Changes(pending(&ws.project, &budget).await?)
    };
    tokio::task::spawn_blocking(move || {
        let db = match &source {
            Source::Files(paths) | Source::Changes(paths) => {
                ensure!(paths.len() <= 1000, "Too many changed files");
                ws.index
                    .snapshot_for(paths.iter().map(String::as_str), &budget)?
            }
            Source::Symbol(_) if executing => ws.index.refresh(&budget)?,
            Source::Symbol(_) => ws.index.snapshot(&budget)?,
        };
        let spring = ws.spring.resolve(&db, &budget)?;
        let selection = Impact::analyze(&ws.project, &db, &spring, source, limits, &budget)?;
        Ok((selection, db))
    })
    .await?
}
