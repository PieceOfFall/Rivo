use super::{Invocation, Registry};
use crate::{
    number,
    schema::{int, string, tool},
};
use anyhow::{Result, bail};
use rivo_insights::failure;
use serde_json::Value;
pub(super) fn register(r: &mut Registry) {
    r.blocking(tool("diagnose_failure","Map JVM exception chains and compiler errors to local source declarations. Returns classified evidence without raw log messages.")
        .opt("log",string(),"Compiler output or Java/Kotlin stack trace, up to 1 MiB.")
        .opt("filePath",string(),"Project file containing the log, mutually exclusive with log.")
        .opt("limit",int(),"Maximum frames or diagnostics, 1 to 200. Default 30.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced(),run);
}
fn run(i: Invocation) -> Result<Value> {
    let p = &i.workspace.project;
    let content;
    let text = match (i.args["log"].as_str(), i.args["filePath"].as_str()) {
        (Some(t), None) => t,
        (None, Some(f)) => {
            content = p.bytes(p.resolve_uri(f)?, failure::LIMIT)?;
            std::str::from_utf8(&content)?
        }
        _ => bail!("Provide exactly one of log or filePath"),
    };
    let db = i.workspace.index.snapshot(&i.budget)?;
    failure::diagnose(p, &db, text, number(&i.args, "limit", 30)?, &i.budget)
}
