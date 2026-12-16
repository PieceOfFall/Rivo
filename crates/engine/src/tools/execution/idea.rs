use super::Invocation;
use crate::number;
use anyhow::{Result, bail, ensure};
use rivo_project::ProjectModel;
use serde_json::{Value, json};

pub(super) fn libraries(i: &Invocation, model: &ProjectModel) -> Result<Value> {
    let scope = i.args["classpath"].as_str().unwrap_or("compile");
    let (tests, runtime) = match scope {
        "compile" => (false, false),
        "runtime" => (false, true),
        "testCompile" => (true, false),
        "test" => (true, true),
        _ => bail!("Expected compile, runtime, testCompile or test classpath"),
    };
    let offset = number(&i.args, "offset", 0)?;
    let limit = number(&i.args, "limit", 100)?;
    ensure!((1..=500).contains(&limit), "limit must be in 1..=500");
    let name = i.args["library"].as_str();
    let libraries = rivo_toolchain::idea::libraries(
        &i.workspace.project,
        model,
        i.args["module"].as_str(),
        tests,
        runtime,
        &i.budget,
    )?;
    let matching = libraries
        .iter()
        .filter(|l| name.is_none_or(|n| n == l.name));
    let total = matching.clone().count();
    let incomplete = matching.clone().any(|l| !l.available);
    let entries = matching.skip(offset).take(limit).collect::<Vec<_>>();
    let next = offset.saturating_add(entries.len());
    let value = json!({"classpath":scope,"total":total,"items":entries,"incomplete":incomplete,"nextOffset":(next<total).then_some(next)});
    ensure!(
        serde_json::to_vec(&value)?.len() <= 4 << 20,
        "Reduce the dependency page size"
    );
    Ok(value)
}
