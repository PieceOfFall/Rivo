use super::{Invocation, Registry, affected, impact};
use crate::{
    Config, number,
    schema::{Access, boolean, int, tool},
};
use anyhow::{Result, ensure};
use rivo_insights::validation::{self, Revision};
use rivo_inspect::Analyzer;
use rivo_project::ProjectModel;
use serde_json::{Value, json};

pub(super) fn register(r: &mut Registry, config: &Config) {
    let mut spec=impact::inputs(tool("validate_changes",
        "Inspect selected revisions and plan affected tests. Build and test execution are opt-in and stop on errors or concurrent source edits."))
        .opt("maxIssues",int(),"Issue page size. Default 100, maximum 500.");
    if config.permits("build_project", Access::Execute) {
        spec = spec
            .opt(
                "build",
                boolean(),
                "Compile the trusted project after successful static checks.",
            )
            .access(Access::Execute);
    }
    if config.permits("run_affected_tests", Access::Execute) {
        spec = spec
            .opt(
                "runTests",
                boolean(),
                "Execute and verify affected JVM tests after successful checks.",
            )
            .opt(
                "maxTests",
                int(),
                "Maximum selected methods. Default 50, maximum 200.",
            )
            .access(Access::Execute);
    }
    r.asynchronous(spec, run);
}

async fn check_revision(i: &Invocation, version: &Revision, out: &mut Value) -> Result<bool> {
    let version = version.clone();
    let p = i.workspace.project.clone();
    let budget = i.budget.clone();
    let changed = tokio::task::spawn_blocking(move || version.changed(&p, &budget)).await??;
    if changed.is_empty() {
        return Ok(true);
    }
    out["changedDuringValidation"] = json!(changed);
    out["status"] = json!("stale");
    Ok(false)
}

async fn run(i: Invocation) -> Result<Value> {
    let build = i.args["build"] == true;
    let tests = i.args["runTests"] == true;
    let limit = number(&i.args, "maxIssues", 100)?;
    ensure!((1..=500).contains(&limit), "maxIssues must be in 1..=500");
    let (selection, snapshot) = impact::with_snapshot(&i).await?;
    let paths = selection.files.clone();
    let ws = i.workspace.clone();
    let budget = i.budget.clone();
    let (revision, analysis) = tokio::task::spawn_blocking(move || {
        let revision = Revision::capture(&ws.project, &snapshot, &paths, &budget)?;
        let mut analyzer = Analyzer::new(&ws.project, &ws.index, &budget)?
            .with_snapshot(snapshot)
            .with_libraries(&ws.libraries);
        let analysis = validation::inspect(&mut analyzer, &paths, limit, &budget)?;
        Ok::<_, anyhow::Error>((revision, analysis))
    })
    .await??;
    let base = |enabled| if enabled { "blocked" } else { "notRequested" };
    let mut out = json!({"status":analysis["status"],"analysis":analysis,"changedFiles":selection.files,
        "impact":{"testCount":selection.tests.len(),"truncated":selection.truncated,
        "affectedCount":selection.affected.len(),"warnings":selection.warnings,"ambiguousReferences":selection.ambiguous},
        "build":{"status":base(build)},"tests":{"status":base(tests)}});
    if !check_revision(&i, &revision, &mut out).await? || out["status"] != "passed" {
        return Ok(out);
    }
    if tests {
        affected::check(&i, &selection)?;
    }
    if build {
        let p = i.workspace.project.clone();
        let budget = i.budget.clone();
        let model =
            tokio::task::spawn_blocking(move || ProjectModel::discover(&p, &budget)).await??;
        let report =
            rivo_toolchain::build(&i.workspace.project, &model, &Default::default(), &i.budget)
                .await?;
        out["build"] = validation::build_summary(&report, limit);
        out["status"] = out["build"]["status"].clone();
        if !check_revision(&i, &revision, &mut out).await? || !report.is_success {
            return Ok(out);
        }
    }
    if tests {
        out["tests"] = affected::execute(&i, &selection).await?;
        out["status"] = match out["tests"]["status"].as_str() {
            Some("passed") => json!("passed"),
            Some("failed") => json!("failed"),
            _ => json!("incomplete"),
        };
        check_revision(&i, &revision, &mut out).await?;
    }
    Ok(out)
}
