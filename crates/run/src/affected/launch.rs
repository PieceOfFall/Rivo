use super::Group;
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_project::{BuildSystem, ProjectModel};
use rivo_toolchain::{build, commands};
use std::path::PathBuf;
use tokio::process::Command;

pub(super) struct Plan {
    pub command: Command,
    pub reports: Project,
    pub dir: PathBuf,
    _temp: Option<tempfile::TempDir>,
}

pub(super) fn check(system: BuildSystem, group: &Group<'_>) -> Result<()> {
    let module = group.module;
    match system {
        BuildSystem::Maven => {
            ensure!(
                !module.dir.contains([',', '\n', '\r']),
                "Unsafe Maven project path"
            );
        }
        BuildSystem::Gradle if module.dir != "." => {
            ensure!(
                module.name.split(':').all(|part| !part.is_empty()
                    && part
                        .chars()
                        .all(|ch| ch.is_alphanumeric() || "_-.".contains(ch))),
                "Invalid Gradle module"
            );
        }
        _ => {}
    }
    Ok(())
}

pub(super) async fn prepare(
    p: &Project,
    model: &ProjectModel,
    group: &Group<'_>,
    budget: &Budget,
) -> Result<Plan> {
    let module = group.module;
    let mut temp = None;
    let mut reports = p.clone();
    let dir = PathBuf::from(&module.dir);
    let (mut command, dir) = match model.system {
        BuildSystem::Maven => {
            let mut cmd = commands::maven(p)?;
            if model.modules.len() > 1 {
                let sub = if module.dir == "." {
                    ".".to_owned()
                } else {
                    format!("./{}", module.dir)
                };
                cmd.args(["-pl", &sub, "-am"]);
            }
            let methods = group
                .methods
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(",");
            cmd.arg(format!("-Dtest={methods}"))
                .arg("-Dsurefire.failIfNoSpecifiedTests=false")
                .arg("test");
            (cmd, dir.join("target/surefire-reports"))
        }
        BuildSystem::Gradle => {
            let mut cmd = commands::gradle(p)?;
            let task = if module.dir == "." {
                ":test".to_owned()
            } else {
                format!(":{}:test", module.name)
            };
            cmd.args(["--rerun-tasks", "--no-build-cache", &task]);
            for method in group.methods.values() {
                cmd.arg("--tests")
                    .arg(format!("{}.{}", method.class, method.method));
            }
            (cmd, dir.join("build/test-results/test"))
        }
        BuildSystem::Plain | BuildSystem::Idea => {
            let built = if rivo_toolchain::idea::isolated(model) {
                rivo_toolchain::idea::build_for(p, model, &module.name, true, budget).await?
            } else {
                build(p, model, &Default::default(), budget).await?
            };
            ensure!(
                built.is_success,
                "Project build failed before JUnit execution. See build_project for diagnostics."
            );
            let entries = if rivo_toolchain::idea::isolated(model) {
                rivo_toolchain::idea::runtime(p, model, &module.name, true, budget)?
            } else {
                crate::launch::runtime(p, model, true)?
            };
            let mut cmd = crate::launch::java(&entries)?;
            let out = tempfile::Builder::new()
                .prefix("test-reports-")
                .tempdir_in(p.cache_dir()?)?;
            cmd.args([
                "org.junit.platform.console.ConsoleLauncher",
                "execute",
                "--disable-ansi-colors",
                "--fail-if-no-tests",
                "--reports-dir",
            ])
            .arg(out.path());
            for selector in group.methods.keys() {
                cmd.arg(format!("--select-method={selector}"));
            }
            reports = Project::open(out.path())?;
            temp = Some(out);
            (cmd, PathBuf::from("."))
        }
    };
    command.current_dir(p.root());
    Ok(Plan {
        command,
        reports,
        dir,
        _temp: temp,
    })
}
