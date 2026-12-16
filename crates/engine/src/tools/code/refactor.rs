use super::{Invocation, Registry};
use crate::schema::{Access, boolean, int, string, tool};
use anyhow::Result;
use rivo_refactor::Rename;
use serde_json::{Value, json};

pub(super) fn register(registry: &mut Registry) {
    registry.blocking(tool("batch_refactor","Plan up to 64 renames against one snapshot and commit them together only when preview is false.")
        .req("renames",json!({"type":"array","items":{"type":"object","required":["pathInProject","symbolName","newName"],"properties":{
            "pathInProject":string(),"symbolName":string(),"newName":string(),"line":int(),"column":int(),
            "contextSnippet":string(),"targetIndex":int(),"applyAutomaticRenamers":boolean()}}}),"Rename operations in original source coordinates.")
        .opt("preview",boolean(),"Return a combined diff without applying (default true).")
        .opt("timeout",int(),"Time limit in milliseconds.").enhanced().access(Access::Write),batch);
    for (name, desc) in [
        (
            "rename_refactoring",
            "Rename a symbol with its resolved references. Use preview first. Check ok and applied and resolve conflicts or ambiguous candidates before retrying.",
        ),
        (
            "preview_refactoring",
            "Preview a proposed rename as a unified source diff. Run configuration contents are hidden.",
        ),
    ] {
        let common = tool(name, desc)
            .req(
                "pathInProject",
                string(),
                "Source file containing a declaration or a reference.",
            )
            .req("symbolName", string(), "Exact current name.")
            .req("newName", string(), "New identifier.")
            .opt(
                "contextSnippet",
                string(),
                "Unique text containing the current name.",
            )
            .opt("line", int(), "1-based source line.")
            .opt("column", int(), "1-based UTF-16 column.")
            .opt(
                "targetIndex",
                int(),
                "1-based index from a previous ambiguous result.",
            )
            .opt(
                "applyAutomaticRenamers",
                boolean(),
                "Rename conventionally named typed fields and locals with the class. Default true.",
            );
        let spec = if name == "rename_refactoring" {
            common
                .opt(
                    "preview",
                    boolean(),
                    "Only inspect the changes. Default false.",
                )
                .access(Access::Write)
        } else {
            common.enhanced()
        };
        registry.blocking(spec, rename);
    }
}

fn rename(i: Invocation) -> Result<Value> {
    let project = &i.workspace.project;
    let request: Rename = serde_json::from_value(i.args)?;
    let snapshot = i.workspace.index.refresh(&i.budget)?;
    let mut plan = if i.enhanced {
        rivo_refactor::plan(project, &snapshot, &request, &i.budget)?
    } else {
        rivo_refactor::plan_idea(project, &snapshot, &request, &i.budget)?
    };
    if i.name == "preview_refactoring" {
        plan.result["diff"] = plan.diff(&i.budget)?.into();
        return Ok(plan.result);
    }
    if request.preview.unwrap_or(false) {
        return Ok(plan.result);
    }
    for change in &plan.changes {
        i.workspace.index.invalidate(&change.path);
    }
    let result = plan.apply(project, &i.budget)?;
    if result["applied"] == true {
        i.workspace.index.rescan();
    }
    Ok(result)
}

fn batch(i: Invocation) -> Result<Value> {
    let requests: Vec<Rename> = serde_json::from_value(i.args["renames"].clone())?;
    anyhow::ensure!(
        requests.iter().all(|r| r.preview.is_none()),
        "Set preview once on the batch, not on individual operations"
    );
    let db = i.workspace.index.refresh(&i.budget)?;
    let project = &i.workspace.project;
    let mut plan = rivo_refactor::batch(project, &db, &requests, &i.budget)?;
    if i.args["preview"].as_bool().unwrap_or(true) {
        plan.result["diff"] = plan.diff(&i.budget)?.into();
        return Ok(plan.result);
    }
    let result = plan.apply(project, &i.budget)?;
    if result["applied"] == true {
        i.workspace.index.rescan();
    }
    Ok(result)
}
