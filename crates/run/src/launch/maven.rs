//! Match an application to one reactor module after a successful build.
//! A named run configuration can omit its module when the output is unique.
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_project::{ProjectModel, maven::Classpath};
use rivo_toolchain::{commands, maven};
use std::{
    env,
    path::{Path, PathBuf},
};

fn module(
    project: &Project,
    model: &ProjectModel,
    configured: Option<&str>,
    class: &str,
    budget: &Budget,
) -> Result<String> {
    if let Some(name) = configured.filter(|s| !s.is_empty()) {
        for candidate in [name, name.strip_suffix(".main").unwrap_or(name)] {
            if let Ok(m) = model.by_name(candidate) {
                return Ok(m.name.clone());
            }
        }
    }
    if let [single] = model.modules.as_slice() {
        return Ok(single.name.clone());
    }
    ensure!(
        !class.contains(['/', '\\']) && !class.split('.').any(str::is_empty),
        "Invalid main class"
    );
    let path = format!("target/classes/{}.class", class.replace('.', "/"));
    let mut owner = None;
    for m in &model.modules {
        budget.check()?;
        if project.require_file(Path::new(&m.dir).join(&path)).is_ok() {
            ensure!(
                owner.is_none(),
                "Ambiguous main class {class}. Specify its module in the run configuration"
            );
            owner = Some(m.name.clone());
        }
    }
    owner.with_context(|| format!("No Maven module contains {class} in target/classes"))
}

pub(super) async fn runtime(
    project: &Project,
    model: &ProjectModel,
    configured: Option<&str>,
    class: &str,
    budget: &Budget,
) -> Result<Vec<PathBuf>> {
    let name = module(project, model, configured, class, budget)?;
    let (p, m, n, b) = (project.clone(), model.clone(), name.clone(), budget.clone());
    let mut plan =
        tokio::task::spawn_blocking(move || maven::paths(&p, &m, &n, Classpath::Runtime, &b))
            .await??;
    if !plan.complete {
        // Maven may have active profiles or a separate repository in settings.
        // Only the trusted launch path may ask the build tool for a classpath.
        let tmp = tempfile::Builder::new()
            .prefix("classpath-")
            .tempdir_in(project.cache_dir()?)?;
        let output = tmp.path().join("paths");
        let mut command = commands::maven(project)?;
        if model.modules.len() > 1 {
            let dir = &model.by_name(&name)?.dir;
            command.args(["--projects", dir, "--also-make"]);
        }
        command
            .arg("dependency:build-classpath")
            .arg("-DincludeScope=runtime")
            .arg(format!("-Dmdep.outputFile={}", output.display()));
        let result = rivo_process::run(command, budget, 512 * 1024).await?;
        ensure!(
            result.success(),
            "Maven could not resolve the runtime classpath for {name}. Check the local repository and active profiles"
        );
        budget.check()?;
        let tmp = Project::open(tmp.path())?;
        let list = String::from_utf8(tmp.bytes("paths", 2 * 1024 * 1024)?)?;
        plan.entries.retain(|p| p.is_dir());
        for file in env::split_paths(list.trim()).filter(|p| !p.as_os_str().is_empty()) {
            ensure!(
                file.is_absolute() && file.is_file(),
                "Maven returned an unavailable runtime artifact"
            );
            ensure!(plan.entries.len() < 16_384, "Too many runtime artifacts");
            plan.entries.push(file);
        }
    }
    Ok(plan.entries)
}
