use super::{Invocation, Registry};
use crate::schema::{boolean, choices, int, string, strings, tool};
use anyhow::{Result, ensure};
use rivo_core::Search;
use serde_json::Value;

pub(super) fn register(tools: &mut Registry) {
    tools.blocking(
        tool(
            "index_project",
            "Reconcile the source index with project files and return cache statistics.",
        )
        .opt("timeout", int(), "Time limit in milliseconds.")
        .enhanced(),
        |i| {
            Ok(serde_json::to_value(
                &i.workspace.index.refresh(&i.budget)?.stats,
            )?)
        },
    );
    for (name, desc) in [
        (
            "search_symbol",
            "Find Java and Kotlin type, member and function declarations by name, initials, wildcard or qualified owner.",
        ),
        (
            "search_text",
            "Find a case-sensitive substring and return UTF-16 match coordinates.",
        ),
        (
            "search_regex",
            "Match a Rust regular expression across source files.",
        ),
        (
            "search_file",
            "Find files by a project-relative glob such as **/pom.xml.",
        ),
        (
            "skill_search",
            "Search files, symbols, literal text or regular expressions by mode.",
        ),
    ] {
        let mut t=tool(name,desc)
            .req("q",string(),"Search expression.")
            .opt("limit",int(),"Maximum results (default 1000, max 5000).")
            .opt("paths",strings(),"Relative glob filters. Prefix excludes with !. A trailing slash searches recursively.");
        if matches!(name, "skill_search" | "search_file") {
            t = t.opt(
                "includeExcluded",
                boolean(),
                "Include ignored files in file searches.",
            );
        }
        if matches!(name, "search_symbol" | "skill_search") {
            t = t.opt(
                "include_external",
                boolean(),
                "Include SDK and dependency symbols.",
            );
        }
        if name == "skill_search" {
            t = t.enhanced().req(
                "mode",
                choices(&["file", "regex", "text", "symbol"]),
                "Search mode.",
            );
        }
        tools.blocking(t, search);
    }
}

fn search(i: Invocation) -> Result<Value> {
    let mode = if i.name == "skill_search" {
        crate::string(&i.args, "mode")?
    } else {
        &i.name[7..]
    };
    if !i.enhanced {
        ensure!(
            i.args["limit"].as_i64().is_none_or(|n| n > 0),
            "limit must be > 0"
        );
    }
    let mut request: Search = serde_json::from_value(i.args.clone())?;
    if !i.enhanced && request.q.trim().is_empty() {
        anyhow::bail!(match mode {
            "file" => "Glob pattern is empty",
            "text" => "Search text is empty",
            "regex" => "Regex pattern is empty",
            _ => "Search query is empty",
        });
    }
    request.idea_compat = !i.enhanced;
    request.resolve_paths(&i.workspace.project)?;
    if mode == "symbol" {
        // The initial project index uses the normal operation deadline.
        // The 10 second search limit begins once the snapshot is ready.
        let project = i.workspace.index.snapshot(&i.budget)?;
        let budget = i.budget.capped(std::time::Duration::from_secs(10));
        let local = project.search(&request, &budget)?;
        if request.include_external {
            i.workspace
                .libraries
                .search(&i.workspace.project, &request, local, &budget)
        } else {
            Ok(local)
        }
    } else {
        match i.workspace.project.search(mode, &request, &i.budget) {
            Err(e) if !i.enhanced && e.is::<rivo_core::InvalidPattern>() => {
                Ok(serde_json::json!({"items":[]}))
            }
            result => result,
        }
    }
}
