use super::{Invocation, Registry};
use crate::schema::{boolean, int, string, tool};
use anyhow::{Context, Result};
use rivo_core::slash;
use serde_json::{Value, json};

pub(super) fn register(registry: &mut Registry) {
    registry.blocking(
        tool(
            "get_repositories",
            "List Git roots relative to the project.",
        ),
        repositories,
    );
    registry.asynchronous(
        tool(
            "git_status",
            "Git porcelain status and summary counters by repository.",
        )
        .opt(
            "repositoryPathRelativeToProject",
            string(),
            "Select the repository containing this path.",
        )
        .opt(
            "includeUntracked",
            boolean(),
            "Include untracked files, default true.",
        )
        .opt(
            "includeIgnored",
            boolean(),
            "Include ignored files, default false.",
        )
        .opt(
            "limit",
            int(),
            "Maximum entries per repository, default 1000.",
        ),
        status,
    );
}

fn repositories(i: Invocation) -> Result<Value> {
    let roots = rivo_vcs::roots(&i.workspace.project, &i.budget)?
        .into_iter()
        .map(|path| json!({"pathRelativeToProject":slash(&path),"vcsName":"Git"}))
        .collect::<Vec<_>>();
    Ok(json!({"roots":roots}))
}
async fn status(i: Invocation) -> Result<Value> {
    let limit = crate::number(&i.args, "limit", 1000).unwrap_or(0);
    anyhow::ensure!(limit > 0, "limit must be > 0");
    let p = i.workspace.project.clone();
    let b = i.budget.clone();
    let mut roots = tokio::task::spawn_blocking(move || rivo_vcs::roots(&p, &b)).await??;
    let project = &i.workspace.project;
    if let Some(path) = i.args["repositoryPathRelativeToProject"].as_str() {
        let rel = project.relative(path)?;
        let root = roots
            .into_iter()
            .filter(|p| rel.starts_with(p))
            .max_by_key(|r| r.components().count())
            .context("No Git repository contains that path")?;
        roots = vec![root]
    }
    let opts = rivo_vcs::Options {
        untracked: i.args["includeUntracked"].as_bool().unwrap_or(true),
        ignored: i.args["includeIgnored"].as_bool().unwrap_or(false),
        limit,
    };
    let mut results = vec![];
    for root in roots {
        results.push(rivo_vcs::status(project, &root, &opts, &i.budget).await?);
    }
    Ok(json!({"repositories":results}))
}
