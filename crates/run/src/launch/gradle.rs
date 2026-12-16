//! Resolve and build just the selected Gradle runtime classpath in a single
//! wrapper invocation. An unknown module needs a unique main class owner.
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_project::ProjectModel;
use rivo_toolchain::gradle::{self, Scope};
use std::path::PathBuf;

pub(super) async fn runtime(
    project: &Project,
    model: &ProjectModel,
    configured: Option<&str>,
    class: &str,
    budget: &Budget,
) -> Result<Vec<PathBuf>> {
    ensure!(
        !class.contains(['/', '\\']) && !class.split('.').any(str::is_empty),
        "Invalid main class"
    );
    let project_path = configured.and_then(|name| {
        [name, name.strip_suffix(".main").unwrap_or(name)]
            .iter()
            .find_map(|q| model.by_name(q).ok())
            .filter(|m| m.dir != "." || model.modules.len() == 1)
            .map(|m| {
                if m.dir == "." {
                    ":".into()
                } else {
                    format!(":{}", m.name)
                }
            })
    });
    let imported = gradle::launch(project, project_path.as_deref(), budget).await?;
    let resource = format!("{}.class", class.replace('.', "/"));
    let mut candidates = imported.modules.iter().filter(|m| {
        m.outputs
            .iter()
            .any(|path| project.require_file(path.join(&resource)).is_ok())
    });
    let module = candidates
        .next()
        .context("No Gradle main source set contains this class")?;
    ensure!(
        candidates.next().is_none(),
        "Ambiguous main class. Select a Gradle module"
    );
    let mut entries = Vec::new();
    for entry in module.entries(Scope::Runtime)? {
        budget.check()?;
        // Gradle includes absent resource directories for empty source sets.
        if entry.file.is_dir() || entry.file.is_file() {
            entries.push(entry.file.clone());
        } else {
            ensure!(
                entry.file.extension().is_none_or(|s| s != "jar"),
                "Missing Gradle runtime artifact"
            );
        }
    }
    ensure!(
        !entries.is_empty() && entries.len() <= 16384,
        "Invalid Gradle runtime classpath"
    );
    Ok(entries)
}
