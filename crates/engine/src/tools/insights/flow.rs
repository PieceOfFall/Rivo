use super::{Invocation, Registry};
use crate::{
    number,
    schema::{choices, int, string, tool},
    string as param,
};
use anyhow::{Result, ensure};
use rivo_insights::flow::{self, Limits, Origin};
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(tool("trace_data_flow","Trace source value transfers through expressions, assignments, parameters and call results. Static candidates only.")
        .opt("symbolFqn",string(),"Method return or field. Use a full signature for overloads.")
        .opt("parameter",string(),"Name of a parameter on symbolFqn.")
        .opt("filePath",string(),"Source position instead of a declaration.")
        .opt("line",int(),"One-based line.")
        .opt("column",int(),"One-based UTF-16 column.")
        .opt("direction",choices(&["forward","backward"]),"Follow uses or sources, default backward.")
        .opt("depth",int(),"Maximum transfer count, default 16, maximum 64.")
        .opt("maxNodes",int(),"Value node limit, default 200, maximum 2000.")
        .opt("maxFiles",int(),"Files parsed during tracing, default 32, maximum 256.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced(),trace);
}
fn trace(i: Invocation) -> Result<Value> {
    let args = &i.args;
    let origin = if let Some(symbol) = args["symbolFqn"].as_str() {
        ensure!(
            ["filePath", "line", "column"]
                .iter()
                .all(|k| args[*k].is_null()),
            "Specify either symbolFqn or a source position"
        );
        Origin::Symbol(symbol, args["parameter"].as_str())
    } else {
        ensure!(args["parameter"].is_null(), "parameter requires symbolFqn");
        Origin::Position(
            param(args, "filePath")?,
            number(args, "line", 0)?,
            number(args, "column", 0)?,
        )
    };
    let limits = Limits {
        depth: number(args, "depth", 16)?,
        nodes: number(args, "maxNodes", 200)?,
        files: number(args, "maxFiles", 32)?,
        forward: args["direction"] == "forward",
    };
    let db = i.workspace.index.snapshot(&i.budget)?;
    let spring = i.workspace.spring.resolve(&db, &i.budget)?;
    flow::trace(
        &i.workspace.project,
        &db,
        &spring,
        origin,
        limits,
        &i.budget,
    )
}
