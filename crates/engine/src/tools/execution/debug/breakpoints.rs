use super::{Invocation, Registry};
use crate::schema::{Access, Tool, boolean, choices, int, string, tool};
use anyhow::{Context, Result, ensure};
use rivo_debug::View;
use serde_json::{Value, json};

fn policy() -> Value {
    choices(&["ALL", "THREAD", "NONE"])
}
fn owners() -> Value {
    choices(&["user", "agent"])
}
fn nullable() -> Value {
    json!({"type":["string","null"]})
}

fn batch(remove: bool) -> Value {
    let mut props =
        json!({"filePath":nullable(),"breakpointId":nullable(),"line":{"type":["integer","null"]}});
    let required = if remove {
        props["owner"] = owners();
        json!(["owner"])
    } else {
        for key in ["condition", "logExpression"] {
            props[key] = nullable();
        }
        for key in [
            "isLogMessage",
            "isLogStack",
            "isCaptureThreadDump",
            "temporary",
            "enabled",
        ] {
            props[key] = boolean();
        }
        props["suspendPolicy"] = policy();
        json!([
            "isLogMessage",
            "isLogStack",
            "isCaptureThreadDump",
            "temporary",
            "suspendPolicy",
            "enabled"
        ])
    };
    json!({"type":"array","items":{"type":"object","properties":props,"required":required}})
}

fn settings(t: Tool) -> Tool {
    t.opt(
        "condition",
        string(),
        "Only trigger when this expression evaluates to true.",
    )
    .opt(
        "logExpression",
        string(),
        "Expression to evaluate and record on hit.",
    )
    .opt(
        "isLogMessage",
        boolean(),
        "Record a source position on hit.",
    )
    .opt("isLogStack", boolean(), "Record the stack on hit.")
    .opt(
        "suspendPolicy",
        policy(),
        "Suspend all threads, the current thread or none.",
    )
    .opt("enabled", boolean(), "Whether this breakpoint is active.")
    .access(Access::Execute)
}
fn target(t: Tool) -> Tool {
    t.opt(
        "breakpointId",
        string(),
        "A previously returned breakpoint ID.",
    )
    .opt("filePath", string(), "Source path inside the project.")
    .opt("line", int(), "1-based source line.")
    .enhanced()
    .access(Access::Execute)
}

pub(super) fn register(registry: &mut Registry) {
    registry.blocking(
        tool(
            "xdebug_list_breakpoints",
            "List JVM and imported project breakpoints, optionally filtered by file.",
        )
        .opt(
            "filePath",
            string(),
            "Only include line breakpoints in this file.",
        )
        .opt("sessionId", string(), "Debug session for hit counts."),
        list,
    );
    registry.blocking(
        tool(
            "xdebug_set_breakpoints",
            "Set or replace line breakpoints and logpoints, in input order.",
        )
        .req(
            "breakpoints",
            batch(false),
            "One to fifty full breakpoint definitions. Use a file and line or a breakpoint ID.",
        )
        .access(Access::Execute),
        change,
    );
    registry.blocking(
        tool(
            "xdebug_remove_breakpoints",
            "Remove project breakpoints by owner and optional location or ID.",
        )
        .req(
            "breakpoints",
            batch(true),
            "One to fifty selectors, defaulting to agent ownership.",
        )
        .access(Access::Execute),
        change,
    );
    registry.blocking(
        tool(
            "jvm_debug_list_method_breakpoints",
            "Get project JVM method breakpoints.",
        ),
        list,
    );
    registry.blocking(
        tool(
            "jvm_debug_list_exception_breakpoints",
            "Get project JVM exception breakpoints.",
        ),
        list,
    );
    registry.blocking(
        settings(
            tool(
                "jvm_debug_set_method_breakpoint",
                "Trace or pause at entry or exit of a JVM method.",
            )
            .req("classPattern", string(), "JVM class name or pattern.")
            .req("methodName", string(), "Method to observe.")
            .opt(
                "watchEntry",
                boolean(),
                "Observe method entry, on by default.",
            )
            .opt("watchExit", boolean(), "Observe method exit."),
        ),
        special,
    );
    registry.blocking(
        settings(
            tool(
                "jvm_debug_set_exception_breakpoint",
                "Observe thrown exceptions of a JVM class and its subclasses.",
            )
            .req("exceptionClass", string(), "Qualified exception name.")
            .opt(
                "notifyCaught",
                boolean(),
                "Observe exceptions with a handler.",
            )
            .opt(
                "notifyUncaught",
                boolean(),
                "Observe exceptions without a handler.",
            ),
        ),
        special,
    );
    registry.blocking(
        settings(
            target(tool(
                "xdebug_set_breakpoint",
                "Create or replace one project breakpoint.",
            ))
            .opt("temporary", boolean(), "Remove on first hit.")
            .opt(
                "isCaptureThreadDump",
                boolean(),
                "Capture all threads on hit.",
            ),
        ),
        change,
    );
    registry.blocking(
        target(tool(
            "xdebug_remove_breakpoint",
            "Remove matching breakpoints for one owner.",
        ))
        .opt("owner", owners(), "Owner to match, defaults to agent."),
        change,
    );
}
fn list(i: Invocation) -> Result<Value> {
    let view = match i.name {
        "jvm_debug_list_method_breakpoints" => View::Methods,
        "jvm_debug_list_exception_breakpoints" => View::Exceptions,
        _ => View::All,
    };
    i.workspace
        .debugger
        .breakpoints
        .list(view, i.args["filePath"].as_str())
}
fn special(i: Invocation) -> Result<Value> {
    i.workspace.debugger.breakpoints.special(
        &i.args,
        i.name == "jvm_debug_set_method_breakpoint",
        &i.budget,
    )
}
fn change(i: Invocation) -> Result<Value> {
    let remove = i.name.starts_with("xdebug_remove");
    let single = i.name.ends_with("_breakpoint");
    let items = if single {
        std::slice::from_ref(&i.args)
    } else {
        i.args["breakpoints"]
            .as_array()
            .context("Expected breakpoints")?
            .as_slice()
    };
    let mut result = i
        .workspace
        .debugger
        .breakpoints
        .batch(items, remove, &i.budget)?;
    if single {
        let mut row = result["results"][0].take();
        ensure!(
            row["success"] == true,
            "{}",
            row["error"].as_str().unwrap_or("Invalid breakpoint")
        );
        row.as_object_mut().unwrap().remove("index");
        row["totalBreakpoints"] = result["totalBreakpoints"].take();
        return Ok(row);
    }
    Ok(result)
}
