//! Built-in exporters. User Groovy and JavaScript programs are never loaded.
mod markup;
mod sql;
mod workbook;

use crate::Table;
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const DELIMITED: &[&str] = &["addColumnHeader", "addRowHeader", "isTransposed"];
const TRANSPOSE: &[&str] = &["isTransposed"];
const FORMATS: &[(&str, &str, &[&str])] = &[
    (
        "SQL Inserts",
        "sql",
        &["addTableDdl", "addComputedColumns", "addGeneratedColumns"],
    ),
    ("SQL Updates", "sql", &[]),
    ("Where Clause", "sql", &[]),
    ("Excel (xlsx)", "xlsx", &["isTransposed", "addQuery"]),
    ("CSV", "csv", DELIMITED),
    ("TSV", "tsv", DELIMITED),
    ("Pipe-separated", "txt", DELIMITED),
    ("Semicolon-separated", "txt", DELIMITED),
    ("SQL-Insert-Multirow", "sql", &[]),
    ("XML", "xml", TRANSPOSE),
    ("One-row", "sql", &[]),
    ("Pretty", "txt", TRANSPOSE),
    ("SQL-Insert-Statements", "sql", &[]),
    ("JSON", "json", &[]),
    ("HTML (js)", "html", TRANSPOSE),
    ("Python-DataFrame", "py", &[]),
    // IDEA advertises both the configurable and the script CSV descriptor.
    // Lookup by name selects the configurable exporter first.
    ("CSV", "csv", TRANSPOSE),
    ("HTML (groovy)", "html", TRANSPOSE),
    ("Markdown", "md", TRANSPOSE),
];

pub fn list(enhanced: bool) -> Value {
    let mut names = BTreeSet::new();
    let entries = FORMATS
        .iter()
        .filter(|(name, _, _)| !enhanced || names.insert(*name))
        .map(|(name, ext, options)| {
            let mut value =
                json!({"extractorName":name,"fileExtension":ext,"isBinary":*ext=="xlsx"});
            if !options.is_empty() {
                value["applicableOptions"] = json!(options);
            }
            value
        })
        .collect::<Vec<_>>();
    json!({"extractors":entries})
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Export {
    pub result_set_id: String,
    pub extractor_name: String,
    pub file_name: String,
    #[serde(default = "yes")]
    pub preview: bool,
    pub export_config: Options,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Options {
    pub excluded_column_indices: BTreeSet<usize>,
    pub add_column_header: Option<bool>,
    pub add_row_header: bool,
    pub add_table_ddl: bool,
    pub is_transposed: bool,
    pub add_computed_columns: bool,
    pub add_generated_columns: bool,
    pub add_query: bool,
}

pub struct Rendered {
    pub extension: &'static str,
    pub bytes: Vec<u8>,
    pub row_count: usize,
}

struct Grid<'a> {
    table: &'a Table,
    selected: Vec<usize>,
    count: usize,
    transpose: bool,
}

impl<'a> Grid<'a> {
    fn height(&self) -> usize {
        if self.transpose {
            self.selected.len()
        } else {
            self.count
        }
    }
    fn width(&self) -> usize {
        if self.transpose {
            self.count + 1
        } else {
            self.selected.len()
        }
    }
    fn name(&self, col: usize) -> String {
        if self.transpose {
            if col == 0 {
                "column".into()
            } else {
                col.to_string()
            }
        } else {
            self.table.columns[self.selected[col]].name.clone()
        }
    }
    fn cell(&self, row: usize, col: usize) -> Option<&'a str> {
        if self.transpose {
            if col == 0 {
                return Some(&self.table.columns[self.selected[row]].name);
            }
            self.table.rows[col - 1][self.selected[row]].as_deref()
        } else {
            self.table.rows[row][self.selected[col]].as_deref()
        }
    }
    fn kind(&self, row: usize, col: usize) -> &str {
        let pos = if self.transpose {
            if col == 0 {
                return "text";
            }
            row
        } else {
            col
        };
        &self.table.columns[self.selected[pos]].type_name
    }
    fn typed(&self, row: usize, col: usize) -> Value {
        let Some(text) = self.cell(row, col) else {
            return Value::Null;
        };
        let kind = self.kind(row, col).to_ascii_lowercase();
        match kind.split([' ', '(']).next().unwrap_or_default() {
            "boolean" | "bool" if matches!(text, "true" | "false" | "t" | "f") => {
                Value::Bool(matches!(text, "true" | "t"))
            }
            "tiny" | "short" | "long" | "longlong" | "integer" | "bigint" | "int" | "int2"
            | "int4" | "int8" | "int32" | "int64" | "smallint" | "float" | "float4" | "float8"
            | "double" | "real" | "decimal" | "numeric" | "number" | "newdecimal" => {
                if let Ok(n) = text.parse::<serde_json::Number>() {
                    return Value::Number(n);
                }
                text.into()
            }
            "json" | "jsonb" => serde_json::from_str(text).unwrap_or_else(|_| text.into()),
            _ => text.into(),
        }
    }
}

pub fn render(
    request: &Export,
    table: &Table,
    page_size: usize,
    query: Option<&str>,
    budget: &Budget,
) -> Result<Rendered> {
    let name = request.extractor_name.as_str();
    let opt = &request.export_config;
    let (_, extension, allowed) = FORMATS
        .iter()
        .find(|(format, _, _)| *format == name)
        .context("Unknown data extractor")?;
    let count = if request.preview {
        page_size.min(table.rows.len())
    } else {
        table.rows.len()
    };
    ensure!(
        opt.excluded_column_indices
            .iter()
            .all(|i| *i < table.columns.len()),
        "Excluded column index out of range"
    );
    let selected = (0..table.columns.len())
        .filter(|i| !opt.excluded_column_indices.contains(i))
        .collect::<Vec<_>>();
    ensure!(!selected.is_empty(), "No exportable columns");
    let grid = Grid {
        table,
        selected,
        count,
        transpose: opt.is_transposed && allowed.contains(&"isTransposed"),
    };
    ensure!(
        grid.width() <= 16384,
        "Too many columns after transposition"
    );
    let bytes = match *extension {
        "xlsx" => workbook::write(&grid, query.filter(|_| opt.add_query), budget)?,
        "sql" => sql::write(&grid, request, budget)?.into_bytes(),
        _ => markup::write(&grid, request, budget)?.into_bytes(),
    };
    ensure!(bytes.len() <= 64 * 1024 * 1024, "Export exceeds 64 MiB");
    Ok(Rendered {
        bytes,
        extension,
        row_count: count,
    })
}
