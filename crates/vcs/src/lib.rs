//! Read-only repository discovery and porcelain v1 decoding.
pub mod changes;
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project, slash};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tokio::process::Command;

pub fn roots(project: &Project, budget: &Budget) -> Result<Vec<PathBuf>> {
    let mut roots = Vec::new();
    for entry in project.walk(false) {
        budget.check()?;
        let entry = entry?;
        if !entry.file_type().is_some_and(|t| t.is_dir()) {
            continue;
        }
        let marker = entry.path().join(".git");
        if marker
            .symlink_metadata()
            .is_ok_and(|meta| meta.is_dir() || meta.is_file())
        {
            roots.push(entry.path().strip_prefix(project.root())?.to_path_buf());
        }
    }
    Ok(roots)
}

fn git(path: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.args([
        "--no-pager",
        "--no-optional-locks",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.untrackedCache=false",
        "-c",
        "status.submoduleSummary=false",
    ])
    .current_dir(path)
    .env("GIT_TERMINAL_PROMPT", "0")
    .env("GIT_CONFIG_NOSYSTEM", "1")
    .env(
        "GIT_CONFIG_GLOBAL",
        if cfg!(windows) { "NUL" } else { "/dev/null" },
    );
    for key in [
        "GIT_WORK_TREE",
        "GIT_DIR",
        "GIT_INDEX_FILE",
        "GIT_CONFIG",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
    ] {
        cmd.env_remove(key);
    }
    cmd
}

pub struct Options {
    pub untracked: bool,
    pub ignored: bool,
    pub limit: usize,
}
pub async fn status(
    project: &Project,
    root: &Path,
    opts: &Options,
    budget: &Budget,
) -> Result<Value> {
    ensure!(opts.limit > 0, "limit must be > 0");
    let path = project.root().join(root);
    let mut filters = git(&path);
    filters.args([
        "config",
        "--name-only",
        "--get-regexp",
        r"^filter\..*\.(clean|process|required)$",
    ]);
    let keys = rivo_process::run(filters, budget, 128 * 1024).await?;
    ensure!(
        keys.code == Some(0) || keys.code == Some(1),
        "Cannot inspect Git config: {}",
        keys.text()
    );
    ensure!(!keys.truncated, "Too many Git filters");
    let mut command = git(&path);
    for key in String::from_utf8(keys.stdout)?.lines() {
        ensure!(key.starts_with("filter."), "Unexpected Git filter name");
        let value = if key.ends_with(".required") {
            "false"
        } else {
            ""
        };
        command.arg("-c").arg(format!("{key}={value}"));
    }
    command.args([
        "status",
        "--porcelain=v1",
        "-z",
        "--ignore-submodules=all",
        "--renames",
    ]);
    command.arg(if opts.untracked {
        "--untracked-files=all"
    } else {
        "--untracked-files=no"
    });
    if opts.ignored {
        command.arg("--ignored");
    }
    let data = rivo_process::run(command, budget, 16 * 1024 * 1024)
        .await?
        .checked()?;
    let mut branch = git(&path);
    branch.args(["symbolic-ref", "-q", "--short", "HEAD"]);
    let branch = rivo_process::run(branch, budget, 4096).await?;
    let branch = match branch.code {
        Some(0) => Some(String::from_utf8(branch.stdout)?.trim_end().to_owned()),
        Some(1) => None,
        _ => anyhow::bail!("Could not identify branch: {}", branch.text()),
    };
    let mut result = decode(&data, opts.limit)?;
    result["repositoryPathRelativeToProject"] = slash(root).into();
    result["currentBranch"] = json!(branch);
    Ok(result)
}

fn decode(raw: &[u8], limit: usize) -> Result<Value> {
    let mut rows = raw.split(|&b| b == 0).filter(|r| !r.is_empty());
    let mut counts = [0; 5];
    let mut total = 0usize;
    let mut entries = vec![];
    while let Some(row) = rows.next() {
        ensure!(row.len() > 3 && row[2] == b' ', "Malformed Git status");
        let (x, y) = (row[0] as char, row[1] as char);
        match &row[..2] {
            b"??" => counts[2] += 1,
            b"!!" => counts[3] += 1,
            b"AA" | b"DD" | b"AU" | b"UA" | b"DU" | b"UD" | b"UU" => counts[4] += 1,
            _ => {
                counts[0] += i32::from(x != ' ');
                counts[1] += i32::from(y != ' ');
            }
        }
        let orig = if matches!(x, 'R' | 'C') || matches!(y, 'R' | 'C') {
            Some(rows.next().context("Missing original Git path")?)
        } else {
            None
        };
        total += 1;
        if entries.len() < limit {
            let mut item = json!({"pathRelativeToRepository":String::from_utf8_lossy(&row[3..]),"indexStatus":x,"workTreeStatus":y});
            if let Some(orig) = orig {
                item["originalPathRelativeToRepository"] = json!(String::from_utf8_lossy(orig));
            }
            entries.push(item);
        }
    }
    Ok(
        json!({"entries":entries,"totalEntries":total,"hasMoreEntries":total>limit,"isClean":total==0,
        "stagedCount":counts[0],"unstagedCount":counts[1],"untrackedCount":counts[2],"ignoredCount":counts[3],"conflictedCount":counts[4]}),
    )
}
