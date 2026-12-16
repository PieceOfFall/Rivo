use super::{Invocation, Registry};
use crate::{
    number,
    schema::{Access, boolean, int, string, strings, tool},
    string as param,
};
use anyhow::Result;
use rivo_vcs::changes::Request;
use serde_json::Value;

pub(super) fn register(tools: &mut Registry) {
    tools.asynchronous(
        tool(
            "get_changelists",
            "List pending tracked changes grouped by changelist, with the active list first.",
        )
        .opt("includeFiles", boolean(), "Include project-relative paths.")
        .opt(
            "maxFilesPerChangelist",
            int(),
            "Maximum paths for each list, default 100.",
        ),
        invoke,
    );
    tools.asynchronous(
        tool(
            "create_changelist",
            "Create a local changelist or return an existing one with the same name.",
        )
        .req("name", string(), "Changelist name.")
        .opt(
            "comment",
            string(),
            "Optional description for a new changelist.",
        )
        .opt("activate", boolean(), "Group future changes in this list.")
        .access(Access::Write),
        invoke,
    );
    tools.asynchronous(
        tool(
            "set_active_changelist",
            "Select a changelist for future modifications.",
        )
        .req("name", string(), "Name of an existing list.")
        .access(Access::Write),
        invoke,
    );
    tools.asynchronous(
        tool(
            "move_changes_to_changelist",
            "Group pending modifications in a changelist without changing the active list.",
        )
        .req("files", strings(), "Paths with pending changes.")
        .req("changeListName", string(), "Target changelist.")
        .opt(
            "createIfMissing",
            boolean(),
            "Create if missing, default true.",
        )
        .opt(
            "comment",
            string(),
            "Optional description when creating the list.",
        )
        .access(Access::Write),
        invoke,
    );
    tools.asynchronous(
        tool(
            "delete_changelist",
            "Delete an inactive changelist, returning pending modifications to the active list.",
        )
        .req("name", string(), "Name of an inactive list.")
        .access(Access::Write),
        invoke,
    );
}
async fn invoke(i: Invocation) -> Result<Value> {
    let args = &i.args;
    let comment = args["comment"].as_str().map(str::to_string);
    let request = match i.name {
        "get_changelists" => Request::List {
            include_files: args["includeFiles"].as_bool().unwrap_or(false),
            limit: number(args, "maxFilesPerChangelist", 100)?,
        },
        "create_changelist" => Request::Create {
            name: param(args, "name")?.into(),
            comment,
            activate: args["activate"].as_bool().unwrap_or(false),
        },
        "set_active_changelist" => Request::Activate {
            name: param(args, "name")?.into(),
        },
        "move_changes_to_changelist" => Request::Move {
            name: param(args, "changeListName")?.into(),
            files: serde_json::from_value(args["files"].clone())?,
            comment,
            create: args["createIfMissing"].as_bool().unwrap_or(true),
        },
        "delete_changelist" => Request::Delete {
            name: param(args, "name")?.into(),
        },
        _ => unreachable!(),
    };
    rivo_vcs::changes::execute(&i.workspace.project, request, &i.budget).await
}
