use super::{Invocation, Registry};
use crate::schema::{Access, boolean, strings, tool};
use anyhow::Result;
use serde_json::Value;

pub(super) fn register(registry: &mut Registry) {
    registry.asynchronous(tool("reformat_file","Format Java, Kotlin or JSON files and return up to 200 lines of unified diff. Returns ok if unchanged.")
        .req("files",strings(),"Project-relative filenames.")
        .opt("optimizeImports",boolean(),"Also remove unused imports and order the rest.")
        .access(Access::Write),format);
    registry.asynchronous(
        tool(
            "optimize_imports",
            "Remove redundant imports and order imports without formatting the file body.",
        )
        .req("files", strings(), "Project-relative Java or Kotlin files.")
        .access(Access::Write),
        format,
    );
}
async fn format(mut i: Invocation) -> Result<Value> {
    let files: Vec<String> = serde_json::from_value(i.args["files"].take())?;
    let reformat = i.name == "reformat_file";
    let optimize = !reformat || i.args["optimizeImports"].as_bool().unwrap_or(false);
    let result = rivo_format::apply(
        &i.workspace.project,
        &files,
        rivo_format::Options {
            reformat,
            optimize,
            idea: !i.enhanced,
        },
        &i.budget,
    )
    .await?;
    if result != "ok" {
        for path in &files {
            i.workspace.index.invalidate(path);
        }
    }
    Ok(result.into())
}
