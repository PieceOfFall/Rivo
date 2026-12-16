//! JVM coverage collection and retained line, class, package and file statistics.
mod agent;
mod jacoco;
mod model;
mod reader;
mod store;
mod unmeasured;

use anyhow::{Context, Result, ensure};
pub use model::Selectors;
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use rivo_project::ProjectModel;
use rivo_run::{Configuration, Target};
use rivo_toolchain::{artifacts, classpath_dirs, commands};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use store::{Metadata, Store};
use tokio::process::Command;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    #[serde(flatten)]
    pub selectors: Selectors,
    pub collect_hit_counts: bool,
    pub coverage_load_timeout: Option<u64>,
    pub timeout: Option<u64>,
}

pub async fn run(
    p: &Project,
    model: &ProjectModel,
    config: &Configuration,
    snapshot: &Snapshot,
    supervisor: &rivo_process::Supervisor,
    options: Options,
    startup: &Budget,
) -> Result<Value> {
    let wait = options.coverage_load_timeout.unwrap_or(30_000);
    let timeout = options.timeout.unwrap_or(120_000);
    ensure!(wait > 0 && timeout > 0, "Timeouts must be positive.");
    ensure!(
        wait <= 3_600_000 && timeout <= 3_600_000,
        "Timeout exceeds one hour"
    );
    options.selectors.check()?;
    let mut paths = agent::source_map(snapshot, startup)?;
    let excluded = paths
        .extract_if(.., |name, _| !options.selectors.includes(name))
        .filter(|(_, path)| options.collect_hit_counts && path.ends_with(".java"))
        .collect();
    let meta = Metadata {
        paths,
        excluded,
        exact: options.collect_hit_counts,
        tests: !matches!(config.target, Target::Main(_)),
    };
    let (store, lock) = Store::create(p, &meta)?;
    let vm = agent::options(&store.dir, &meta)?;
    let cmd = rivo_run::prepare(p, model, config, &vm, startup).await?;
    startup.check()?;
    let session = supervisor.start(p, &config.name, cmd)?;
    let status = session
        .wait(Duration::from_millis(timeout), &startup.cancel)
        .await?;
    let output = session.preview(16384).await?;
    let mut value = json!({"runId":store.id,"sessionId":session.id,"output":output});
    if let Some(code) = status {
        value["exitCode"] = code.into();
    }
    if status.is_none() || output.ends_with("<truncated>") {
        value["fullOutputPath"] = json!(session.path);
    }
    let state = load_with_timeout(
        p,
        &store,
        startup,
        Duration::from_millis(wait),
        Some((lock, session)),
    )
    .await?;
    value["coverageStatus"] = json!(state);
    if state == "pending" {
        value["message"] =
            json!("Coverage is still loading. Poll coverage_get_status with this run ID.");
    }
    Ok(value)
}

pub enum Query<'a> {
    Status,
    File(&'a str),
    Stats(Selectors),
}
pub async fn query(p: &Project, id: &str, request: Query<'_>, budget: &Budget) -> Result<Value> {
    let store = Store::lookup(p, id)?;
    let status = matches!(request, Query::Status);
    let wait = if status {
        Duration::from_millis(250)
    } else {
        budget.remaining()
    };
    let state = load_with_timeout(p, &store, budget, wait, None).await?;
    if status {
        return Ok(json!({"runId":id,"coverageStatus":state}));
    }
    ensure!(
        state == "loaded",
        "Coverage data for run '{id}' is still pending."
    );
    let report = tokio::task::spawn_blocking(move || store.read()).await??;
    budget.check()?;
    match request {
        Query::File(path) => report.file(p, id, path),
        Query::Stats(selectors) => report.stats(p, id, &selectors),
        Query::Status => unreachable!(),
    }
}

async fn load_with_timeout(
    project: &Project,
    store: &Store,
    budget: &Budget,
    wait: Duration,
    active: Option<(rivo_core::ExclusiveLock, rivo_process::Session)>,
) -> Result<&'static str> {
    if store.loaded() {
        return Ok("loaded");
    }
    let p = project.clone();
    let run = store.clone();
    let cancel = budget.cancel.clone();
    let task = tokio::spawn(async move {
        let lock = if let Some((lock, session)) = active {
            if session.code().is_none()
                && session
                    .wait(Duration::from_secs(3600), &cancel)
                    .await?
                    .is_none()
            {
                session.stop();
                anyhow::bail!("Coverage run exceeded one hour")
            }
            lock
        } else {
            match rivo_core::ExclusiveLock::try_open(run.dir.join(".lock")) {
                Ok(lock) => lock,
                Err(std::fs::TryLockError::WouldBlock) => return Ok::<_, anyhow::Error>("pending"),
                Err(err) => return Err(err.into()),
            }
        };
        if run.loaded() {
            return Ok("loaded");
        }
        let processing = Budget::new(cancel, Duration::from_secs(300));
        let meta = run.metadata()?;
        let raw = run.dir.join(if meta.exact {
            "session.ic"
        } else {
            "session.exec"
        });
        ensure!(
            raw.is_file(),
            "JVM did not write coverage data. Check the process output."
        );
        ensure!(
            raw.metadata()?.len() <= store::LIMIT,
            "Coverage data exceeds 128 MiB"
        );
        if !meta.exact {
            generate_xml(&p, &run, &meta, &processing).await?;
        }
        tokio::task::spawn_blocking(move || {
            let _guard = lock;
            let report = if meta.exact {
                let data = store::bytes(&run.dir.join("session.ic"))?;
                let mut report = reader::decode(&data, &meta.paths, &processing)?;
                unmeasured::collect(&p, &meta, &mut report, &processing)?;
                report
            } else {
                let data = store::bytes(&run.dir.join("report.xml"))?;
                jacoco::decode(std::str::from_utf8(&data)?, &meta.paths, &processing)?
            };
            processing.check()?;
            run.save(&report)
        })
        .await??;
        Ok("loaded")
    });
    match tokio::time::timeout(wait, task).await {
        Ok(result) => result?,
        Err(_) => Ok("pending"),
    }
}

async fn generate_xml(p: &Project, store: &Store, meta: &Metadata, budget: &Budget) -> Result<()> {
    let mut cmd = Command::new(commands::java_tool("java"));
    cmd.arg("-Xmx512m")
        .arg("-jar")
        .arg(artifacts::required("jacoco-cli")?)
        .arg("report")
        .arg(store.dir.join("session.exec"));
    let roots = output_dirs(p, meta.tests, budget)?;
    ensure!(!roots.is_empty(), "No compiled classes to analyze");
    for path in roots {
        cmd.arg("--classfiles").arg(path);
    }
    cmd.arg("--xml")
        .arg(store.dir.join("report.xml"))
        .arg("--quiet");
    let output = rivo_process::run(cmd, budget, 1024 * 1024).await?;
    output.checked().context("JaCoCo report failed")?;
    Ok(())
}

fn output_dirs(
    p: &Project,
    tests: bool,
    budget: &Budget,
) -> Result<std::collections::BTreeSet<std::path::PathBuf>> {
    let model = ProjectModel::discover(p, budget)?;
    let cache = p.cache_dir()?.canonicalize()?;
    let mut roots = std::collections::BTreeSet::new();
    for path in classpath_dirs(p, &model, tests)? {
        if !path.is_dir() || path.components().any(|x| x.as_os_str() == "resources") {
            continue;
        }
        let root = path.canonicalize()?;
        if root.starts_with(p.root()) || root.starts_with(&cache) {
            roots.insert(root);
        }
    }
    Ok(roots)
}
