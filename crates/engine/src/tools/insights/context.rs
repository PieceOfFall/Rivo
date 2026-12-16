use super::{Invocation, Registry};
use crate::{
    number,
    schema::{int, string, tool},
    tools::code::pinpoint,
};
use anyhow::{Result, ensure};
use rivo_insights::context::{self, Limits};
use rivo_java::Resolver;
use serde_json::Value;

pub(super) fn register(r: &mut Registry) {
    r.blocking(tool("understand_project","Map modules, language usage, entry points, tests and framework evidence without executing project code.")
        .opt("module",string(),"Exact project module name.")
        .opt("limit",int(),"Maximum modules, entry points and dependencies per list. Default 50, maximum 250.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced(),project);
    r.blocking(tool("get_smart_context","Read relevant local declarations, calls and tests under a shared source character budget.")
        .opt("symbolFqn",string(),"Exact signature or a unique name, instead of a source position.")
        .opt("filePath",string(),"Project-relative source path.")
        .opt("line",int(),"One-based line.")
        .opt("column",int(),"One-based UTF-16 column.")
        .opt("maxChars",int(),"Total Unicode characters of excerpt text. Default 12000, maximum 128000.")
        .opt("maxSnippets",int(),"Maximum distinct declarations. Default 16, maximum 80.")
        .opt("depth",int(),"Distance from the target, 0 to 4. Default 1.")
        .opt("timeout",int(),"Time limit in milliseconds.")
        .enhanced(),smart);
}
fn project(i: Invocation) -> Result<Value> {
    let ws = &i.workspace;
    let (model, _) = rivo_toolchain::gradle::workspace(&ws.project, &i.budget)?;
    let db = ws.index.snapshot(&i.budget)?;
    let spring = ws.spring.resolve(&db, &i.budget)?;
    context::project(
        &model,
        &db,
        &spring,
        i.args["module"].as_str(),
        number(&i.args, "limit", 50)?,
        &i.budget,
    )
}
fn smart(i: Invocation) -> Result<Value> {
    ensure!(
        i.args["symbolFqn"].is_null() || (i.args["line"].is_null() && i.args["column"].is_null()),
        "Specify either a position or symbolFqn"
    );
    let limits = Limits {
        chars: number(&i.args, "maxChars", 12000)?,
        snippets: number(&i.args, "maxSnippets", 16)?,
        depth: number(&i.args, "depth", 1)?,
    };
    let ws = &i.workspace;
    let db = ws.index.snapshot(&i.budget)?;
    let target = pinpoint(&i, &mut Resolver::new(&db))?.symbol;
    let spring = ws.spring.resolve(&db, &i.budget)?;
    context::smart(&ws.project, &db, &spring, target, limits, &i.budget)
}
