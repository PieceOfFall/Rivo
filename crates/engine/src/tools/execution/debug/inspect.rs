use super::{Invocation, Registry, scoped};
use crate::schema::{Tool, int, string, strings};
use anyhow::{Context, Result};
use rivo_debug::Inspect;
use serde_json::Value;

fn frame(t: Tool) -> Tool {
    t.opt("frameIndex", int(), "Zero-based stack frame index.")
}
fn depth(t: Tool) -> Tool {
    frame(t).opt("depth", int(), "Expansion depth for nested values.")
}

pub(super) fn register(registry: &mut Registry) {
    let page = |t: Tool| {
        t.opt("offset", int(), "First item offset.")
            .opt("limit", int(), "Maximum entries.")
    };
    registry.asynchronous(
        page(scoped(
            "xdebug_get_threads",
            "List debug session threads and their states.",
        )),
        inspect,
    );
    registry.asynchronous(
        page(
            scoped(
                "xdebug_get_stack",
                "Inspect source positions in a suspended stack.",
            )
            .opt(
                "threadId",
                string(),
                "Thread identifier returned by xdebug_get_threads.",
            ),
        ),
        inspect,
    );
    registry.asynchronous(
        depth(scoped(
            "xdebug_get_frame_values",
            "Show variables, parameters and nested fields in the selected frame.",
        )),
        inspect,
    );
    registry.asynchronous(
        depth(
            scoped(
                "xdebug_get_value_by_path",
                "Read a nested debugger value without invoking application methods.",
            )
            .req("path", strings(), "Variable, then fields or array indices."),
        ),
        inspect,
    );
    registry.asynchronous(depth(scoped("xdebug_evaluate_expression","Evaluate a Java expression in the suspended frame. Method calls can change the program.")
        .req("expression",string(),"Java expression.")),inspect);
    registry.asynchronous(
        frame(
            scoped(
                "xdebug_set_variable",
                "Assign a value to a local, field or array element.",
            )
            .req("path", strings(), "Variable path.")
            .req("newValue", string(), "Expression for the new value."),
        ),
        inspect,
    );
}

async fn inspect(i: Invocation) -> Result<Value> {
    let session = i.workspace.debugger.session(i.args["sessionId"].as_str())?;
    let signed = |key: &str| match i.args.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(v) => v.as_i64().context("Number out of range"),
    };
    let index = signed("frameIndex")?;
    let raw_depth = signed("depth")?;
    anyhow::ensure!(raw_depth >= 0, "Depth cannot be negative.");
    anyhow::ensure!(raw_depth <= 16, "Depth cannot exceed 16");
    let depth = raw_depth as u32;
    let offset = signed("offset")?;
    anyhow::ensure!(offset >= 0, "Offset cannot be negative.");
    let limit = |default| -> Result<usize> {
        let value = if i.args["limit"].is_null() {
            default
        } else {
            signed("limit")?
        };
        anyhow::ensure!(value > 0, "Limit must be positive.");
        Ok(value.try_into()?)
    };
    let get = |key| crate::string(&i.args, key).map(str::to_owned);
    let path = || serde_json::from_value(i.args["path"].clone());
    let request = match i.name {
        "xdebug_get_threads" => Inspect::Threads {
            enhanced: i.enhanced,
            offset: offset.try_into()?,
            limit: limit(50)?,
        },
        "xdebug_get_stack" => Inspect::Stack {
            offset: offset.try_into()?,
            enhanced: i.enhanced,
            limit: limit(200)?.try_into()?,
            thread: i.args["threadId"].as_str().map(str::to_owned),
        },
        "xdebug_get_frame_values" => Inspect::Frame { index, depth },
        "xdebug_get_value_by_path" => Inspect::Read {
            index,
            depth,
            path: path()?,
            enhanced: i.enhanced,
        },
        "xdebug_evaluate_expression" => Inspect::Eval {
            index,
            depth,
            expression: get("expression")?,
        },
        "xdebug_set_variable" => Inspect::Write {
            index,
            path: path()?,
            enhanced: i.enhanced,
            value: get("newValue")?,
        },
        _ => unreachable!(),
    };
    session.inspect(request, &i.budget).await
}
