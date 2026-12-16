use anyhow::{Result, ensure};
use rivo_core::{Budget, Project, slash};
use std::collections::BTreeMap;

pub(super) async fn paths(
    project: &Project,
    budget: &Budget,
) -> Result<BTreeMap<String, Option<String>>> {
    let p = project.clone();
    let b = budget.clone();
    let roots = tokio::task::spawn_blocking(move || crate::roots(&p, &b)).await??;
    let mut paths = BTreeMap::new();
    for root in roots {
        let opts = crate::Options {
            untracked: false,
            ignored: false,
            limit: 100_000,
        };
        let status = crate::status(project, &root, &opts, budget).await?;
        ensure!(
            status["hasMoreEntries"] != true,
            "Too many pending changes for changelists"
        );
        for row in status["entries"].as_array().unwrap() {
            let path = root.join(row["pathRelativeToRepository"].as_str().unwrap());
            let before = row["originalPathRelativeToRepository"]
                .as_str()
                .map(|s| slash(&root.join(s)));
            paths.insert(slash(&path), before);
        }
        ensure!(
            paths.len() <= 100_000,
            "Too many pending changes for changelists"
        );
    }
    Ok(paths)
}
