use super::{Registry, db_tool};
use crate::{
    number,
    schema::{int, string as text},
    string,
};
use serde_json::{Value, json};

fn file() -> Value {
    json!({"type":"object","required":["filePath"],"properties":{
        "filePath":text(),"charset":{"type":["string","null"]},
        "firstColumnIsHeader":{"type":["boolean","null"]},"firstRowIsHeader":{"type":["boolean","null"]},
        "csvFormat":{"type":["object","null"],"required":["valueSeparator","recordSeparator","quote","nullText","trimWhitespace"],
            "properties":{"valueSeparator":text(),"recordSeparator":text(),"quote":text(),
            "quoteEscape":{"type":["string","null"]},"nullText":text(),"trimWhitespace":{"type":"boolean"}}}
    }})
}

fn options() -> Value {
    let flag = json!({"type":"boolean"});
    json!({"type":"object","required":["excludedColumnIndices","addColumnHeader","addRowHeader","addTableDdl","isTransposed","addComputedColumns","addGeneratedColumns","addQuery"],
        "properties":{"excludedColumnIndices":{"type":"array","items":int()},
            "addColumnHeader":flag,"addRowHeader":flag,"addTableDdl":flag,"isTransposed":flag,
            "addComputedColumns":flag,"addGeneratedColumns":flag,"addQuery":flag
        }
    })
}

fn sample_limit(args: &Value) -> anyhow::Result<usize> {
    if let Some(n) = args["sampleRowLimit"].as_i64()
        && n < 0
    {
        anyhow::bail!(
            "MCP tool call has been failed: Requested element count {n} is less than zero."
        );
    }
    number(args, "sampleRowLimit", 10)
}

pub(super) fn register(r: &mut Registry) {
    r.blocking(
        crate::schema::tool(
            "list_data_extractors",
            "List output formats and the options that apply to each.",
        ),
        |i| Ok(rivo_database::extractors(i.enhanced)),
    );
    r.blocking(db_tool("export_query_result","Export a cached result into a new file at the project root. Preview is the default. Existing paths are never overwritten.")
        .req("resultSetId",text(),"Result id returned by a query or a preview.")
        .req("extractorName",text(),"An exact name returned by list_data_extractors.")
        .req("exportConfig",options(),"Export settings. Use an empty object for defaults.")
        .req("fileName",text(),"Bare name without an extension or path.")
        .opt("preview",crate::schema::boolean(),"Write only the first cached page to a _preview file. Default true."),
        |i|i.workspace.database.export(serde_json::from_value(i.args)?,&i.budget));

    r.asynchronous(db_tool("inspect_import_file","Inspect a delimited, JSON, Parquet or spreadsheet file in the project. Returns a short preview, repaired headers and a cached source id.")
        .req("source",file(),"Absolute project file path and optional decoding settings.")
        .opt("sampleRowLimit",int(),"Maximum number of sample rows to return."),
        |i|async move{
            let mut report=i.workspace.database.inspect_file(
                serde_json::from_value(i.args["source"].clone())?,
                sample_limit(&i.args)?,i.enhanced,&i.budget
            ).await?;
            if !i.enhanced{
                compact_csv_format(&mut report);
            }
            Ok(report)
        });
    r.blocking(
        db_tool(
            "inspect_import_query",
            "Inspect columns, types and sample rows in a cached file or read-only query.",
        )
        .req(
            "resultSetId",
            text(),
            "File inspection or read-only query result id.",
        )
        .opt("sampleRowLimit", int(), "Maximum number of sample rows."),
        |i| {
            let mut report = i
                .workspace
                .database
                .inspect_query(string(&i.args, "resultSetId")?, sample_limit(&i.args)?)?;
            if !i.enhanced {
                compact_csv_format(&mut report);
            }
            Ok(report)
        },
    );
}

// Kotlin's wire format omits default fields. Preserve explicit dialect changes
// so a preview can still describe a non-standard delimiter or NULL encoding.
fn compact_csv_format(report: &mut Value) {
    let Some(format) = report
        .get_mut("resultSet")
        .and_then(|s| s.get_mut("csvFormat"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    if format.get("quoteEscape").is_none_or(Value::is_null)
        && let Some(quote) = format.get("quote").and_then(Value::as_str)
    {
        format.insert("quoteEscape".into(), json!(quote.repeat(2)));
    }
    let defaults = json!({"valueSeparator":",","recordSeparator":"\n","quote":"\"","nullText":"","trimWhitespace":false});
    format.retain(|key, value| defaults.get(key) != Some(value));
}
