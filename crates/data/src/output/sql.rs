//! Generate reviewable, unexecuted ANSI SQL. The bare output filename
//! supplies the target identifier for an arbitrary query result.
use super::{Export, Grid};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_db_core::identifier;
use serde_json::Value;
use std::fmt::Write;

fn literal(g: &Grid, row: usize, col: usize) -> String {
    match g.typed(row, col) {
        Value::Null => "NULL".into(),
        Value::Bool(true) => "TRUE".into(),
        Value::Bool(false) => "FALSE".into(),
        Value::Number(n) => n.to_string(),
        _ => format!(
            "'{}'",
            g.cell(row, col).unwrap_or_default().replace('\'', "''")
        ),
    }
}
fn predicate(name: &str, value: &str) -> String {
    if value == "NULL" {
        format!("{name} IS NULL")
    } else {
        format!("{name} = {value}")
    }
}

pub(super) fn write(g: &Grid, request: &Export, budget: &Budget) -> Result<String> {
    let name = request.extractor_name.as_str();
    let table = identifier(&request.file_name, '"')?;
    let keys = (0..g.width())
        .map(|i| identifier(&g.name(i), '"'))
        .collect::<Result<Vec<_>>>()?;
    let mut text = String::new();
    if name == "SQL Inserts" && request.export_config.add_table_ddl {
        let fields = keys
            .iter()
            .enumerate()
            .map(|(i, key)| {
                let sql_type = match g.kind(0, i).to_ascii_lowercase().as_str() {
                    "bool" | "boolean" => "BOOLEAN",
                    "int4" | "int8" | "integer" | "bigint" | "long" | "longlong" | "int2" => {
                        "BIGINT"
                    }
                    "numeric" | "decimal" | "newdecimal" | "double precision" | "number"
                    | "float8" => "DECIMAL",
                    "date" => "DATE",
                    _ => "TEXT",
                };
                format!("{key} {sql_type}")
            })
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(text, "CREATE TABLE {table} ({fields});")?;
    }
    let prefix = format!("INSERT INTO {table} ({}) VALUES ", keys.join(", "));
    if name == "SQL Updates" {
        ensure!(
            keys.len() >= 2,
            "SQL Updates requires a key and at least one value"
        );
        text.push_str("-- Verify that the first selected column uniquely identifies each row.\n");
    }
    for row in 0..g.height() {
        budget.check()?;
        let vals = (0..g.width())
            .map(|col| literal(g, row, col))
            .collect::<Vec<_>>();
        match name {
            "SQL Updates" => {
                let set = keys
                    .iter()
                    .zip(&vals)
                    .skip(1)
                    .map(|(k, v)| format!("{k} = {v}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(
                    text,
                    "UPDATE {table} SET {set} WHERE {};",
                    predicate(&keys[0], &vals[0])
                )?;
            }
            "Where Clause" => {
                text.push_str(if row == 0 { "WHERE (" } else { "\n   OR (" });
                text.push_str(
                    &keys
                        .iter()
                        .zip(&vals)
                        .map(|(k, v)| predicate(k, v))
                        .collect::<Vec<_>>()
                        .join(" AND "),
                );
                text.push(')');
            }
            "One-row" => writeln!(text, "({})", vals.join(", "))?,
            "SQL-Insert-Multirow" => {
                if row == 0 {
                    text.push_str(&prefix)
                } else {
                    text.push_str(",\n")
                }
                write!(text, "({})", vals.join(", "))?;
                if row + 1 == g.height() {
                    text.push_str(";\n");
                }
            }
            _ => writeln!(text, "{prefix}({});", vals.join(", "))?,
        }
        ensure!(text.len() <= 64 * 1024 * 1024, "Export exceeds 64 MiB");
    }
    Ok(text)
}
