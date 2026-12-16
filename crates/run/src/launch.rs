mod gradle;
mod maven;
use crate::{Configuration, Target};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_project::{BuildSystem, ProjectModel};
use rivo_toolchain::{BuildRequest, build, classpath_dirs, commands};
use std::{env, ffi::OsString, path::PathBuf};
use tokio::process::Command;

/// Preserve structured diagnostics across launch boundaries. The transport
/// can choose how to render a compiler failure without parsing Debug output.
#[derive(Debug)]
pub struct LaunchBuildError(pub rivo_toolchain::Report);

impl LaunchBuildError {
    pub fn first_error(&self) -> Option<&rivo_toolchain::Problem> {
        self.0.problems.iter().find(|p| p.kind == "ERROR")
    }
}
impl std::fmt::Display for LaunchBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Build failed before launch")?;
        if self.0.timed_out {
            return write!(f, ": compilation timed out");
        }
        if let Some(problem) = self.first_error() {
            if let Some(file) = &problem.file {
                write!(f, ": {file}")?;
                if let Some(line) = problem.line {
                    write!(f, ":{line}")?;
                }
            }
            write!(f, ": {}", problem.message)?;
        }
        Ok(())
    }
}
impl std::error::Error for LaunchBuildError {}

async fn compile(
    p: &Project,
    model: &ProjectModel,
    cfg: &Configuration,
    budget: &Budget,
) -> Result<()> {
    let report = if rivo_toolchain::idea::isolated(model)
        && let Some(module) = cfg.module.as_deref().filter(|s| !s.is_empty())
    {
        rivo_toolchain::idea::build_for(
            p,
            model,
            module,
            matches!(cfg.target, Target::Test { .. }),
            budget,
        )
        .await?
    } else {
        build(p, model, &BuildRequest::default(), budget).await?
    };
    if !report.is_success {
        return Err(LaunchBuildError(report).into());
    }
    Ok(())
}

/// The executable and all argument vectors are constructed separately.
pub async fn prepare(
    p: &Project,
    model: &ProjectModel,
    cfg: &Configuration,
    extra_vm: &[OsString],
    budget: &Budget,
) -> Result<Command> {
    budget.check()?;
    let cwd = if let Some(path) = cfg.cwd.as_ref().filter(|s| !s.is_empty()) {
        let raw = path.replace("$MODULE_WORKING_DIR$", ".");
        let target = p.root().join(p.relative(raw)?).canonicalize()?;
        ensure!(
            target.starts_with(p.root()) && target.is_dir(),
            "Working directory is outside the project"
        );
        target
    } else {
        p.root().to_owned()
    };
    let args = rivo_process::literal_arguments(cfg.args.as_deref().unwrap_or_default());
    let vm = rivo_process::literal_arguments(cfg.vm.as_deref().unwrap_or_default());
    let mut command = match &cfg.target {
        Target::Main(class) => {
            if model.system != BuildSystem::Gradle {
                compile(p, model, cfg, budget).await?;
            }
            ensure!(
                !class.is_empty() && !class.starts_with(['-', '@']),
                "Invalid main class"
            );
            let entries = if model.system == BuildSystem::Gradle {
                gradle::runtime(p, model, cfg.module.as_deref(), class, budget).await?
            } else if model.system == BuildSystem::Maven {
                maven::runtime(p, model, cfg.module.as_deref(), class, budget).await?
            } else if rivo_toolchain::idea::isolated(model) {
                let name = rivo_toolchain::idea::owner(
                    p,
                    model,
                    cfg.module.as_deref(),
                    class,
                    false,
                    budget,
                )?;
                rivo_toolchain::idea::runtime(p, model, &name, false, budget)?
            } else {
                runtime(p, model, false)?
            };
            let mut cmd = java(&entries)?;
            cmd.args(vm).args(extra_vm).arg(class).args(args);
            cmd
        }
        Target::Test { class, method } => {
            ensure!(
                !class.is_empty() && !class.starts_with(['-', '@']),
                "Invalid test class"
            );
            match model.system {
                BuildSystem::Maven => {
                    let mut cmd = commands::maven(p)?;
                    let selector = if let Some(m) = method {
                        format!("{class}#{m}")
                    } else {
                        class.clone()
                    };
                    cmd.arg(format!("-Dtest={selector}"))
                        .arg("-Dsurefire.failIfNoSpecifiedTests=false");
                    let vm = vm
                        .iter()
                        .cloned()
                        .chain(extra_vm.iter().map(|s| s.to_string_lossy().into_owned()))
                        .collect::<Vec<_>>();
                    if !vm.is_empty() {
                        cmd.arg(format!("-DargLine={}", vm.join(" ")));
                    }
                    cmd.arg("test").args(args);
                    cmd
                }
                BuildSystem::Gradle => {
                    ensure!(
                        extra_vm.is_empty(),
                        "Use a direct JUnit launch for debugger JVM arguments"
                    );
                    let mut cmd = commands::gradle(p)?;
                    let selector = if let Some(m) = method {
                        format!("{class}.{m}")
                    } else {
                        class.clone()
                    };
                    cmd.args(["test", "--tests", &selector]).args(args);
                    cmd
                }
                _ => {
                    compile(p, model, cfg, budget).await?;
                    let entries = if rivo_toolchain::idea::isolated(model) {
                        let name = rivo_toolchain::idea::owner(
                            p,
                            model,
                            cfg.module.as_deref(),
                            class,
                            true,
                            budget,
                        )?;
                        rivo_toolchain::idea::runtime(p, model, &name, true, budget)?
                    } else {
                        runtime(p, model, true)?
                    };
                    let mut cmd = java(&entries)?;
                    cmd.args(vm)
                        .args(extra_vm)
                        .args(["org.junit.platform.console.ConsoleLauncher", "execute"]);
                    if let Some(m) = method {
                        cmd.arg(format!("--select-method={class}#{m}"));
                    } else {
                        cmd.arg(format!("--select-class={class}"));
                    }
                    cmd.args(args);
                    cmd
                }
            }
        }
        Target::Maven(goals) => {
            ensure!(
                extra_vm.is_empty(),
                "Cannot attach launch arguments to a Maven task"
            );
            let mut cmd = commands::maven(p)?;
            cmd.args(goals).args(args);
            cmd
        }
        Target::Gradle(tasks) => {
            ensure!(
                extra_vm.is_empty(),
                "Cannot attach launch arguments to a Gradle task"
            );
            let mut cmd = commands::gradle(p)?;
            cmd.args(tasks).args(args);
            cmd
        }
    };
    command.current_dir(cwd).envs(&cfg.env);
    Ok(command)
}
pub(super) fn java(classpath: &[PathBuf]) -> Result<Command> {
    let sdk = rivo_toolchain::jdk::project_home()?;
    let mut cmd = Command::new(rivo_toolchain::jdk::tool(&sdk, "java"));
    rivo_toolchain::jdk::project_environment(&mut cmd, &sdk)?;
    cmd.arg("-classpath").arg(env::join_paths(classpath)?);
    Ok(cmd)
}

pub(super) fn runtime(p: &Project, model: &ProjectModel, tests: bool) -> Result<Vec<PathBuf>> {
    let mut entries = classpath_dirs(p, model, tests)?;
    for module in &model.modules {
        let resources = module
            .resources
            .iter()
            .chain(module.test_resources.iter().filter(|_| tests));
        for path in resources {
            if p.root().join(path).is_dir() {
                let root = p.subproject(path)?;
                entries.push(root.root().to_owned());
                ensure!(
                    entries.len() <= 16_384,
                    "Too many application classpath entries"
                );
            }
        }
    }
    entries.extend(commands::kotlin_libs());
    Ok(entries)
}
