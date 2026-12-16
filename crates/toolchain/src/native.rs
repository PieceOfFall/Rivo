mod publish;
pub(crate) mod scoped;
mod selection;
use crate::jdk;
use crate::{BuildRequest, OUTPUT_CAP, Problem, Report, classpath_dirs, commands, output_dir};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_process::run;
use rivo_project::ProjectModel;
use std::{env, fs, path::PathBuf};

#[derive(Default)]
struct Inputs {
    java: Vec<PathBuf>,
    kotlin: Vec<PathBuf>,
    sources: Vec<PathBuf>,
    classpath: Vec<PathBuf>,
    fingerprint: String,
    target: Option<u16>,
}

fn inputs(
    p: Project,
    model: ProjectModel,
    req: BuildRequest,
    budget: Budget,
    isolated: bool,
) -> Result<Inputs> {
    let selected = !req.files_to_rebuild.is_empty();
    let files = selection::files(&p, &req, &budget)?;
    let mut input = Inputs::default();
    let mut size = 0;
    let mut hash = blake3::Hasher::new();
    let home = jdk::project_home()?;
    hash.update(b"native-v2");
    hash.update(home.as_os_str().as_encoded_bytes());
    hash.update(&jdk::major(&home).unwrap_or(0).to_le_bytes());
    for module in &model.modules {
        hash.update(
            module
                .java_version
                .as_deref()
                .unwrap_or_default()
                .as_bytes(),
        );
        hash.update(&[0]);
    }
    for file in files {
        budget.check()?;
        let bytes = p.bytes(&file, rivo_core::MAX_FILE_BYTES)?;
        size += bytes.len();
        ensure!(
            size <= 384 * 1024 * 1024,
            "Compilation unit exceeds 384 MiB"
        );
        hash.update(file.as_os_str().as_encoded_bytes());
        hash.update(blake3::hash(&bytes).as_bytes());
        match file.extension().and_then(|s| s.to_str()) {
            Some("java") => input.java.push(p.root().join(file)),
            Some("kt") => input.kotlin.push(p.root().join(file)),
            _ => anyhow::bail!("Only Java and Kotlin source files can be compiled directly"),
        }
    }
    for m in &model.modules {
        for path in m.sources.iter().chain(&m.tests) {
            let dir = p.root().join(path);
            if dir.is_dir() {
                input.sources.push(dir);
            }
        }
    }
    input.sources.push(p.root().to_owned());
    if isolated {
        if !input.kotlin.is_empty() {
            input.classpath = commands::kotlin_libs();
        }
        return Ok(input);
    }
    input.classpath = classpath_dirs(&p, &model, true)?;
    if !selected {
        input
            .classpath
            .retain(|p| p.is_dir() || p.extension().is_some_and(|s| s == "jar"));
    }
    if !input.kotlin.is_empty() {
        hash.update(jdk::tools_home()?.as_os_str().as_encoded_bytes());
        input.classpath.extend(commands::kotlin_libs());
    }
    let own = output_dir(&p)?;
    if !selected {
        input.classpath.retain(|path| *path != own);
    }
    for path in &input.classpath {
        hash.update(path.as_os_str().as_encoded_bytes());
        if let Ok(meta) = fs::metadata(path) {
            hash.update(&meta.len().to_le_bytes());
            if let Ok(time) = meta.modified().and_then(|t| {
                t.duration_since(std::time::UNIX_EPOCH)
                    .map_err(std::io::Error::other)
            }) {
                hash.update(&time.as_nanos().to_le_bytes());
            }
        }
    }
    input.fingerprint = hash.finalize().to_hex().to_string();
    Ok(input)
}

pub async fn compile(
    p: &Project,
    model: &ProjectModel,
    req: &BuildRequest,
    budget: &Budget,
) -> Result<Report> {
    let mut expanded = req.clone();
    if !req.files_to_rebuild.is_empty() {
        let (scope, names, b) = (p.clone(), req.files_to_rebuild.clone(), budget.clone());
        expanded.files_to_rebuild =
            tokio::task::spawn_blocking(move || selection::sources(&scope, &names, &b)).await??;
        if expanded.files_to_rebuild.is_empty() {
            // Never turn a resource-only selection into a full rebuild.
            budget.check()?;
            return Ok(Report {
                is_success: true,
                timed_out: false,
                problems: Vec::new(),
            });
        }
    }
    let req = &expanded;
    if crate::idea::isolated(model)
        || matches!(
            model.system,
            rivo_project::BuildSystem::Maven | rivo_project::BuildSystem::Gradle
        ) && !req.files_to_rebuild.is_empty()
    {
        return scoped::compile(p, model, req, None, budget).await;
    }
    let data = (p.clone(), model.clone(), req.clone(), budget.clone());
    let inputs = tokio::task::spawn_blocking(move || inputs(data.0, data.1, data.2, data.3, false))
        .await??;
    if inputs.java.is_empty() && inputs.kotlin.is_empty() {
        return Ok(Report {
            is_success: false,
            problems: vec![Problem::error("No Java or Kotlin sources to compile")],
            timed_out: false,
        });
    }
    let all = req.files_to_rebuild.is_empty();
    let target = output_dir(p)?;
    let base = target.parent().context("Missing build folder")?;
    fs::create_dir_all(base)?;
    let stamp = target.join(".rivo-compiled");
    if all
        && !req.rebuild
        && fs::read_to_string(&stamp).as_deref().ok() == Some(&inputs.fingerprint)
    {
        return Ok(Report {
            is_success: true,
            problems: vec![],
            timed_out: false,
        });
    }
    let work = tempfile::Builder::new()
        .prefix("compile-")
        .tempdir_in(base)?;
    let stage = work.path().join("classes");
    fs::create_dir(&stage)?;
    let report = compile_units(p, model, &inputs, work.path(), &stage, budget).await?;
    if !report.is_success {
        return Ok(report);
    }
    let problems = report.problems;
    if all {
        publish::replace(work.path(), &stage, &target, &inputs.fingerprint)?;
    } else {
        merge_outputs(&stage, &target, budget)?;
    }
    Ok(Report {
        is_success: true,
        timed_out: false,
        problems,
    })
}

fn merge_outputs(stage: &std::path::Path, target: &std::path::Path, budget: &Budget) -> Result<()> {
    fs::create_dir_all(target)?;
    fs::write(target.join(".rivo-compiled"), "partial")?;
    let mut dirs = vec![stage.to_owned()];
    while let Some(next) = dirs.pop() {
        for entry in fs::read_dir(next)? {
            budget.check()?;
            let path = entry?.path();
            let dest = target.join(path.strip_prefix(stage)?);
            if path.is_dir() {
                fs::create_dir_all(&dest)?;
                dirs.push(path);
            } else {
                fs::rename(path, dest)?;
            }
        }
    }
    Ok(())
}

/// Check an isolated source tree with the same SDK constraints as direct
/// compilation. No build plugins run and no persistent output is installed.
pub async fn verify_sources(
    p: &Project,
    model: &ProjectModel,
    classpath: Vec<PathBuf>,
    budget: &Budget,
) -> Result<Report> {
    let project = p.clone();
    let project_model = model.clone();
    let limit = budget.clone();
    let mut source_set = tokio::task::spawn_blocking(move || {
        inputs(project, project_model, BuildRequest::default(), limit, true)
    })
    .await??;
    source_set.classpath.extend(classpath);
    let work = tempfile::Builder::new().prefix("verify-").tempdir()?;
    let stage = work.path().join("classes");
    fs::create_dir(&stage)?;
    compile_units(p, model, &source_set, work.path(), &stage, budget).await
}

async fn compile_units(
    p: &Project,
    model: &ProjectModel,
    inputs: &Inputs,
    work: &std::path::Path,
    stage: &std::path::Path,
    budget: &Budget,
) -> Result<Report> {
    let mut classpath = inputs.classpath.clone();
    classpath.insert(0, stage.to_owned());
    let mut problems = vec![];
    let home = jdk::project_home()?;
    let mut levels = inputs
        .java
        .iter()
        .chain(&inputs.kotlin)
        .filter_map(|path| model.module_for(path.strip_prefix(p.root()).ok()?))
        .filter_map(|m| jdk::version(m.java_version.as_deref()?));
    let level = levels.next();
    ensure!(
        levels.all(|v| Some(v) == level),
        "Mixed Java targets require separate per-module builds"
    );
    let level = inputs.target.or(level);
    if !inputs.kotlin.is_empty() {
        let mut cmd = jdk::kotlin_compiler(&home, level)?;
        cmd.current_dir(p.root())
            .args(&inputs.kotlin)
            .args(&inputs.java)
            .arg("-classpath")
            .arg(env::join_paths(&classpath)?)
            .arg("-d")
            .arg(stage);
        let out = run(cmd, budget, OUTPUT_CAP).await?;
        if !out.success() {
            return Ok(Report::from_output(p, &out));
        }
        problems.extend(Problem::parse(p, &out));
    }
    if !inputs.java.is_empty() {
        let mut cmd = jdk::compiler(&home, level)?;
        // Produce complete type and package names directly from javac.
        cmd.arg("-Xdiags:verbose")
            .arg(if jdk::major(&home) == Some(8) {
                "-XDdiags=-simpleNames"
            } else {
                "-XDdiags.formatterOptions=-simpleNames"
            });
        cmd.current_dir(p.root())
            .args([
                "-J-Duser.language=en",
                "-J-Duser.country=US",
                "-proc:none",
                "-parameters",
                "-encoding",
                "UTF-8",
                "-g",
                "-implicit:none",
            ])
            .arg("-classpath")
            .arg(env::join_paths(&classpath)?)
            .arg("-sourcepath")
            .arg(env::join_paths(&inputs.sources)?)
            .arg("-d")
            .arg(stage);
        let mut list = String::new();
        for file in &inputs.java {
            let name = file.to_str().context("Invalid Java source path")?;
            ensure!(
                !name.contains(['\r', '\n']),
                "Unsupported newline in Java source path"
            );
            list.push_str(&format!(
                "\"{}\"\n",
                name.replace('\\', "\\\\").replace('"', "\\\"")
            ));
        }
        let args = work.join("sources.txt");
        fs::write(&args, list)?;
        cmd.arg(format!("@{}", args.display()));
        let out = run(cmd, budget, OUTPUT_CAP).await?;
        if !out.success() {
            return Ok(Report::from_output(p, &out));
        }
        problems.extend(Problem::parse(p, &out));
    }
    budget.check()?;

    Ok(Report {
        is_success: true,
        timed_out: false,
        problems,
    })
}
