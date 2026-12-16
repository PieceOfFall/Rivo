//! Collect one recording in a private disposable directory. JFR may include
//! environment variables, JVM arguments, paths and other sensitive details.
use crate::{Options, analyze};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use rivo_project::ProjectModel;
use rivo_run::{Configuration, Target};
use serde_json::Value;
use std::{ffi::OsString, sync::Arc};

pub async fn profile(
    project: &Project,
    model: &ProjectModel,
    cfg: &Configuration,
    snapshot: Arc<Snapshot>,
    options: Options,
    budget: &Budget,
) -> Result<Value> {
    options.validate()?;
    ensure!(
        matches!(cfg.target, Target::Main(_)),
        "Select a JVM application for JFR profiling"
    );
    ensure!(
        !cfg.vm
            .as_deref()
            .is_some_and(|v| v.contains("FlightRecorder") || v.contains("StartFlightRecording")),
        "Remove existing JFR options from the configuration before profiling"
    );
    budget.check()?;
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let base = project.cache_dir()?.canonicalize()?;
    let dir = builder.prefix("flight-").tempdir_in(base)?;
    let repository = dir
        .path()
        .to_str()
        .context("JFR requires a UTF-8 cache directory")?;
    ensure!(
        !repository.contains([',', '\n', '\r']),
        "Use a cache directory without commas or newlines for JFR"
    );
    let filename = "session.jfr";
    let mut vm = vec![
        OsString::from(format!("-XX:FlightRecorderOptions=repository={repository}")),
        OsString::from(format!(
            "-XX:StartFlightRecording=name=rivo,settings=profile,maxsize=32m,dumponexit=true,filename={repository}/{filename}"
        )),
    ];
    // HotSpot 8 otherwise has very few usable PC-to-source mappings in
    // optimized loops. Keep explicit VM choices in saved configurations.
    if rivo_toolchain::jdk::major(&rivo_toolchain::jdk::project_home()?) == Some(8)
        && !cfg.vm.as_deref().is_some_and(|v| {
            v.contains("DebugNonSafepoints") || v.contains("-XX:-UnlockDiagnosticVMOptions")
        })
    {
        vm.push("-XX:+UnlockDiagnosticVMOptions".into());
        vm.push("-XX:+DebugNonSafepoints".into());
    }
    let cmd = rivo_run::prepare(project, model, cfg, &vm, budget).await?;
    let output = rivo_process::run(cmd, budget, 0).await?;
    ensure!(!output.timed_out, "JFR run timed out");
    budget.check()?;
    let status = output.code;
    ensure!(
        dir.path().join(filename).is_file(),
        "The application did not produce a recording (exit code {status:?}). Use a JFR-enabled runtime such as OpenJDK 8u262 or newer and let it exit normally."
    );
    let budget = budget.clone();
    tokio::task::spawn_blocking(move || {
        let root = Project::open(dir.path())?;
        let mut report = analyze(&root, filename, &snapshot, options, &budget)?;
        report["exitCode"] = status.into();
        dir.close()
            .context("Could not remove the temporary recording")?;
        Ok(report)
    })
    .await?
}
