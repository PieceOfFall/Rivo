use super::{Invocation, Registry};
use crate::{
    number,
    schema::{choices, int, string, strings, tool},
    string as param,
};
use anyhow::{Result, ensure};
use rivo_core::slash;
use rivo_java::{CallOptions, Definition, Direction, Resolver};
use serde_json::{Value, json};

pub(super) fn register(tools: &mut Registry) {
    tools.asynchronous(
        tool(
            "get_symbol_info",
            "Resolve a symbol at a source position and display its declaration and documentation.",
        )
        .req(
            "filePath",
            string(),
            "Project-relative Java or Kotlin source path.",
        )
        .req("line", int(), "1-based line.")
        .req("column", int(), "1-based UTF-16 column."),
        info,
    );
    for name in ["analyze_calls", "get_call_hierarchy"] {
        let t=tool(name,"Explore callers or callees of a method. Pass an exact signature for overloads, and treePath and childOffset to continue.")
            .req("symbolFqn",string(),"Qualified callable name, optionally with parameter types.")
            .req("analysisKind",choices(&["INCOMING_CALLS","OUTGOING_CALLS"]),"Direction of the call tree.")
            .opt("depth",int(),"Maximum levels below the selected subtree (default 5).")
            .opt("maxChildren",int(),"Maximum children per node (default 50).")
            .opt("maxNodes",int(),"Total number of nodes (default 1000).")
            .opt("treePath",strings(),"Exact path copied from a previous result.")
            .opt("childOffset",int(),"Skip this many children at the selected root.")
            .opt("timeout",int(),"Time limit in milliseconds.");
        tools.blocking(
            if name == "analyze_calls" {
                t
            } else {
                t.enhanced()
            },
            calls,
        );
    }

    for (name, desc) in [
        (
            "find_usages",
            "Find resolved references to a declaration by qualified signature or source position.",
        ),
        (
            "find_implementations",
            "Find subclasses or overriding declarations of a type or method.",
        ),
    ] {
        tools.blocking(
            tool(name, desc)
                .opt(
                    "symbolFqn",
                    string(),
                    "Qualified signature. Alternatively use filePath, line and column.",
                )
                .opt("filePath", string(), "Project-relative source path.")
                .opt("line", int(), "1-based line.")
                .opt("column", int(), "1-based UTF-16 column.")
                .opt("offset", int(), "Skip this many results.")
                .opt("limit", int(), "Page size, default 200.")
                .opt("timeout", int(), "Time limit in milliseconds.")
                .enhanced(),
            related,
        );
    }
}
pub(in crate::tools) fn pinpoint(i: &Invocation, r: &mut Resolver<'_>) -> Result<Definition> {
    if let Some(query) = i.args["symbolFqn"].as_str() {
        ensure!(
            i.args["filePath"].is_null(),
            "Specify either symbolFqn or a source position"
        );
        return Ok(r.db.lookup(query)?.into());
    }
    let path = slash(
        &i.workspace
            .project
            .resolve_uri(param(&i.args, "filePath")?)?,
    );
    let line = number(&i.args, "line", 0)?;
    let column = number(&i.args, "column", 0)?;
    match r.at(&path, line, column) {
        Err(err) if path.ends_with(".java") => {
            rivo_framework::mapstruct::Mappings::collect(r.db, &i.budget)?
                .at(&i.workspace.project, r.db, &path, line, column)?
                .ok_or(err)
        }
        result => result,
    }
}
/// The IDE computes an offset relative to the start of the requested line.
/// Only emulate this for read-only documentation. Edits require an exact hit.
fn documentation_position(i: &Invocation, path: &str) -> Result<(usize, usize)> {
    if i.enhanced {
        return Ok((number(&i.args, "line", 0)?, number(&i.args, "column", 0)?));
    }
    i.workspace.project.require_file(path)?;
    let raw = i.workspace.project.text(path)?;
    let text = rivo_core::normalized(&raw);
    let doc = rivo_core::Lines::new(&text);
    let line = i.args["line"].as_i64().unwrap_or_default();
    let col = i.args["column"].as_i64().unwrap_or_default();
    ensure!(
        line > 0 && line as usize <= doc.line_count(),
        "Line number is out of bounds of the document"
    );
    let requested = rivo_core::Position {
        line: line as usize,
        column: 1,
    };
    let begin = doc.offset(requested)?;
    if col > 0
        && col as usize <= doc.line(line as usize)?.len() + 1
        && doc.line(line as usize)?.is_ascii()
    {
        return Ok((line as usize, col as usize));
    }
    let offset = text[..begin].encode_utf16().count() as i128 + i128::from(col) - 1;
    let units = text.encode_utf16().count();
    ensure!(
        (0..=units as i128).contains(&offset),
        "Line and column {line}:{col}(offset={offset}) is out of bounds (file has {units} characters)"
    );
    let pos = doc.position(rivo_core::byte_offset(&text, offset as usize)?)?;
    Ok((pos.line, pos.column))
}

async fn info(i: Invocation) -> Result<Value> {
    let ws = i.workspace.clone();
    let timer = i.budget.clone();
    let enhanced = i.enhanced;
    let pos = tokio::task::spawn_blocking(move || -> Result<_> {
        let path = slash(
            &i.workspace
                .project
                .resolve_uri(param(&i.args, "filePath")?)?,
        );
        let (line, column) = documentation_position(&i, &path)?;
        let db = i.workspace.index.snapshot_for([path.as_str()], &i.budget)?;
        let mut resolver = Resolver::new(&db);
        let source_info = |d, snippet| {
            i.workspace
                .libraries
                .source_info(&i.workspace.project, &db, d, snippet, &i.budget)
        };
        let target = if enhanced {
            resolver.at(&path, line, column)
        } else {
            resolver.navigation_at(&path, line, column)
        };
        match target {
            Ok(d) if !enhanced => {
                let at = db.definition_span(d);
                let on_definition = db.path(d.symbol.file) == path
                    && at.line as usize == line
                    && (at.column as usize
                        ..at.column as usize + db.definition_name(d).encode_utf16().count())
                        .contains(&column);
                Ok(Ok(source_info(d, !on_definition)?))
            }
            Ok(d) => Ok(Ok(db.symbol_info(&i.workspace.project, d, 1)?)),
            Err(err) => {
                if path.ends_with(".java") {
                    use rivo_classpath::CompiledInfo;
                    match i.workspace.libraries.compiled_info(
                        &i.workspace.project,
                        &db,
                        &path,
                        (line, column),
                        &i.budget,
                    )? {
                        CompiledInfo::Found(value) => return Ok(Ok(value)),
                        CompiledInfo::Unresolved(error) if enhanced => return Err(error),
                        CompiledInfo::Unresolved(_) => return Ok(Ok(json!({"documentation":""}))),
                        CompiledInfo::NoTarget => {}
                    }
                    if let Some(info) = i.workspace.libraries.sdk_info(
                        &i.workspace.project,
                        &db,
                        &path,
                        (line, column),
                        &i.budget,
                    )? {
                        return Ok(Ok(info));
                    }
                }
                if path.ends_with(".java")
                    && let Some(d) = i.workspace.mapstruct.resolve(&db, &i.budget)?.at(
                        &i.workspace.project,
                        &db,
                        &path,
                        line,
                        column,
                    )?
                {
                    return Ok(Ok(if enhanced {
                        db.symbol_info(&i.workspace.project, d, 1)?
                    } else {
                        source_info(d, true)?
                    }));
                }
                if !enhanced {
                    if let Some(package) =
                        db.package_info(&i.workspace.project, &path, line, column, &i.budget)?
                    {
                        return Ok(Ok(package));
                    }
                    if let Some(documented) =
                        db.documented_at(&i.workspace.project, &path, line, column)?
                    {
                        return Ok(Ok(source_info(documented, false)?));
                    }
                    if let Some(info) = i.workspace.libraries.unresolved_method_info(
                        &i.workspace.project,
                        &db,
                        &path,
                        (line, column),
                        &i.budget,
                    )? {
                        return Ok(Ok(info));
                    }
                    if column > 1
                        && let Ok(prev) = resolver.at(&path, line, column - 1)
                    {
                        return Ok(Ok(source_info(prev, false)?));
                    }
                }
                Ok(Err((db, path, line, column, err)))
            }
        }
    })
    .await??;
    match pos {
        Ok(value) => Ok(value),
        Err((db, path, line, column, err)) => {
            let value = ws
                .libraries
                .documentation(&ws.project, &db, &path, line, column, &timer)
                .await?;
            timer.check()?;
            match value {
                Some(value) => Ok(value),
                None if !enhanced => Ok(serde_json::json!({"documentation":""})),
                None => Err(err),
            }
        }
    }
}
fn calls(i: Invocation) -> Result<Value> {
    let db = i.workspace.index.snapshot(&i.budget)?;
    let query = param(&i.args, "symbolFqn")?.to_owned();
    for key in ["maxChildren", "maxNodes"] {
        ensure!(
            i.args[key].as_i64().is_none_or(|n| n > 0),
            "{key} must be positive"
        );
    }
    for key in ["depth", "childOffset"] {
        ensure!(
            i.args[key].as_i64().is_none_or(|n| n >= 0),
            "{key} must not be negative"
        );
    }
    let direction = if i.args["analysisKind"] == "OUTGOING_CALLS" {
        Direction::Outgoing
    } else {
        Direction::Incoming
    };
    let mut args = i.args;
    args.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    let mut options: CallOptions = serde_json::from_value(args)?;
    options.idea_compat = !i.enhanced;
    let root = i.workspace.libraries.call_tree(
        &i.workspace.project,
        db,
        &query,
        direction,
        &options,
        &i.budget,
    )?;
    if i.name == "analyze_calls" {
        Ok(Value::String(root.render()?))
    } else {
        Ok(serde_json::to_value(root)?)
    }
}
fn related(i: Invocation) -> Result<Value> {
    let db = i
        .workspace
        .index
        .snapshot_for(i.args["filePath"].as_str(), &i.budget)?;
    let mut r = Resolver::new(&db);
    let d = pinpoint(&i, &mut r)?;
    let offset = number(&i.args, "offset", 0)?;
    let limit = number(&i.args, "limit", 200)?;
    ensure!((1..=5000).contains(&limit), "limit must be 1..5000");
    let (items, total, ambiguous): (Vec<_>, _, _) = if i.name == "find_usages" {
        let usage = r.usages(d, &i.budget)?;
        let total = usage.references.len();
        let mut items: Vec<_> = usage
            .references
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|id| db.reference_position(id))
            .collect();
        let mappings = i.workspace.mapstruct.resolve(&db, &i.budget)?;
        let (extra, positions) = mappings.references(
            &i.workspace.project,
            &db,
            d,
            offset.saturating_sub(total),
            limit - items.len(),
            &i.budget,
        )?;
        items.extend(positions);
        (items, total + extra, usage.ambiguous.len())
    } else {
        ensure!(d.parameter.is_none(), "Expected a type or method");
        let ids = r.implementations(d.symbol, &i.budget)?;
        let total = ids.len();
        (
            ids.into_iter()
                .skip(offset)
                .take(limit)
                .map(|id| db.describe(id))
                .collect(),
            total,
            0,
        )
    };
    let next = offset.saturating_add(items.len());
    Ok(
        json!({"target":db.describe_definition(d),"total":total,"items":items,"ambiguous":ambiguous,"nextOffset":(next<total).then_some(next)}),
    )
}
