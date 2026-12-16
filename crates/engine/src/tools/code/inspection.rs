use super::{Invocation, Registry};
use crate::schema::{boolean, int, string, strings, tool};
use anyhow::{Result, ensure};
use rivo_core::slash;
use rivo_inspect::{Analyzer, Severity};
use serde_json::{Value, json};

pub(super) fn register(registry: &mut Registry) {
    registry.blocking(
        tool(
            "get_file_problems",
            "Check a file for errors and optionally warnings, with 1-based source locations.",
        )
        .req("filePath", string(), "Project-relative file.")
        .opt("errorsOnly", boolean(), "Report only errors by default.")
        .opt("timeout", int(), "Time limit in milliseconds."),
        file,
    );
    registry.blocking(tool("lint_files","Check multiple project files, skipping duplicates and reporting unanalyzed files separately.")
        .req("files",strings(),"Project-relative files.")
        .opt("min_severity",string(),"warning, strong_warning or error.")
        .opt("timeout",int(),"Time limit in milliseconds."),batch);
}

fn file(i: Invocation) -> Result<Value> {
    let p = &i.workspace.project;
    let path = slash(&p.resolve_uri(crate::string(&i.args, "filePath")?)?);
    if !i.enhanced {
        p.require_file(&path)?;
    }
    let min = if i.args["errorsOnly"].as_bool().unwrap_or(true) {
        Severity::Error
    } else {
        Severity::WeakWarning
    };
    let mut analyzer = Analyzer::new(p, &i.workspace.index, &i.budget)?
        .with_libraries(&i.workspace.libraries)
        .with_idea_compatibility(!i.enhanced);
    match analyzer.check(&path, min, &i.budget) {
        Ok(items) => {
            let errors:Vec<_>=items.iter().map(|p|json!({"severity":p.severity,"description":p.description,"line":p.line,"column":p.column,"lineContent":p.line_text})).collect();
            Ok(json!({"filePath":path,"errors":errors}))
        }
        Err(_) if i.budget.remaining().is_zero() && !i.budget.cancel.is_cancelled() => {
            Ok(json!({"filePath":path,"errors":[],"timedOut":true}))
        }
        Err(e) => Err(e),
    }
}
fn batch(mut i: Invocation) -> Result<Value> {
    let files: Vec<String> = serde_json::from_value(i.args["files"].take())?;
    ensure!(!files.is_empty(), "files must contain at least one path");
    if !i.enhanced {
        let project = &i.workspace.project;
        for path in &files {
            i.budget.check()?;
            project.require_file(project.resolve_uri(path)?)?;
        }
    }
    let min = Severity::minimum(i.args["min_severity"].as_str().unwrap_or("warning"))?;
    let mut analyzer = Analyzer::new(&i.workspace.project, &i.workspace.index, &i.budget)?
        .with_libraries(&i.workspace.libraries)
        .with_idea_compatibility(!i.enhanced);
    let mut batch = analyzer.batch(&files, min, &i.budget)?;
    if !i.enhanced {
        batch.items.retain(|row| {
            !row.problems.is_empty() || row.timed_out || row.not_analyzed_reason.is_some()
        });
    }
    Ok(serde_json::to_value(batch)?)
}
