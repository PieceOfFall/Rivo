//! Load a bounded file independently of database access.
mod charset;
mod delimited;
mod objects;
mod records;
mod spreadsheet;
mod types;

use crate::{Column, Row, Table};
use anyhow::{Context, Result, ensure};
pub use delimited::Format;
pub use records::Preview;
use rivo_core::{Budget, MAX_FILE_BYTES, Project};
use rivo_db_core::{MAX_COLUMNS, MAX_ROWS};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Source {
    pub file_path: PathBuf,
    pub charset: Option<String>,
    pub csv_format: Option<Format>,
    pub first_column_is_header: Option<bool>,
    pub first_row_is_header: Option<bool>,
}

pub struct Loaded {
    pub table: Table,
    pub info: FileInfo,
}

/// Immutable metadata for a file snapshot. It carries no path to reopen.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub source_name: String,
    pub first_column_is_header: Option<bool>,
    pub first_row_is_header: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_preview: Option<String>,
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub skipped_records: usize,
    #[serde(skip)]
    pub format: Option<Format>,
    #[serde(skip)]
    pub loader_id: Option<&'static str>,
}

pub fn samples(table: &Table, id: &str, limit: usize) -> Result<Value> {
    let columns = table
        .columns
        .iter()
        .enumerate()
        .map(|(i, c)| json!({"index":i,"name":c.name,"typeName":c.type_name}))
        .collect::<Vec<_>>();
    let mut bytes = 0;
    let mut rows = Vec::new();
    for row in table.rows.iter().take(limit) {
        bytes += row
            .iter()
            .map(|v| v.as_ref().map_or(0, String::len) + 3)
            .sum::<usize>();
        if bytes > 1024 * 1024 {
            break;
        }
        rows.push(
            row.iter()
                .map(|c| c.as_deref().unwrap_or(""))
                .collect::<Vec<_>>(),
        );
    }
    Ok(json!({"resultSetId":id,"columns":columns,"sampleRows":rows}))
}

impl FileInfo {
    /// Normalize only the public preview. Parsing and imports use the
    /// original record separator, quoted fields and decoded table cells.
    pub fn idea_preview(&mut self, auto_detected: bool) {
        if let Some(text) = &mut self.file_preview {
            *text = text
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .split('\n')
                .take(20)
                .collect::<Vec<_>>()
                .join("\n");
        }
        if auto_detected
            && let Some(format) = &mut self.format
            && format.record_separator == "\r\n"
        {
            format.record_separator = "\n".to_owned();
        }
    }

    pub fn bytes(&self) -> usize {
        let dialect = self.format.as_ref().map_or(0, |f| {
            f.null_text.capacity()
                + f.value_separator.capacity()
                + f.record_separator.capacity()
                + f.quote.capacity()
                + f.quote_escape.as_ref().map_or(0, String::capacity)
        });
        size_of::<Self>()
            + self.source_name.capacity()
            + self.file_preview.as_ref().map_or(0, String::capacity)
            + self.warnings.capacity() * size_of::<String>()
            + self.warnings.iter().map(String::capacity).sum::<usize>()
            + dialect
    }

    pub fn report(&self, table: &Table, id: &str, limit: usize) -> Result<Value> {
        let mut report = serde_json::to_value(self)?;
        let mut set = samples(table, id, limit)?;
        if let Some(format) = &self.format {
            set["csvFormat"] = serde_json::to_value(format)?;
        }
        if let Some(loader) = self.loader_id {
            set["loaderId"] = loader.into();
        }
        report["resultSet"] = set;
        Ok(report)
    }
}

fn source_bytes(project: &Project, path: &Path) -> Result<Vec<u8>> {
    ensure!(path.is_absolute(), "File not found: {}", path.display());
    project.bytes(path, MAX_FILE_BYTES).map_err(|error| {
        if error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            anyhow::anyhow!("File not found: {}", path.display())
        } else {
            error
        }
    })
}

impl Source {
    fn load_local(&self, p: &Project, preview: Preview, budget: &Budget) -> Result<Loaded> {
        budget.check()?;
        let bytes = source_bytes(p, &self.file_path)?;
        let path = &self.file_path;
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .context("Invalid file name")?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let mut info = FileInfo {
            source_name: name.to_owned(),
            ..Default::default()
        };
        let scripted = matches!(
            ext.as_str(),
            "xlsx" | "xls" | "parquet" | "json" | "jsonl" | "ndjson"
        );
        ensure!(
            !scripted || self.first_column_is_header.is_none(),
            "firstColumnIsHeader is supported for delimited text only"
        );
        if matches!(ext.as_str(), "xlsx" | "xls") {
            let rows = spreadsheet::read(&bytes, &ext, budget)?;
            info.loader_id = Some(if ext == "xls" { "XLS" } else { "XLSX" });
            info.first_row_is_header = self.first_row_is_header.unwrap_or(false);
            let table = from_rows(rows, info.first_row_is_header, &mut info.warnings)?;
            return Ok(Loaded { table, info });
        }
        ensure!(
            !bytes.starts_with(b"%PDF-") && !bytes.starts_with(b"PK\x03\x04"),
            "Unsupported binary file"
        );
        let charset = self.charset.as_deref().unwrap_or("UTF-8");
        let text = charset::decode(&bytes, charset)?;
        info.file_preview = Some(text.chars().take(4096).collect());
        if matches!(ext.as_str(), "json" | "jsonl" | "ndjson") {
            info.loader_id = Some("JSON");
            let table = objects::read(&text, ext != "json", budget)?;
            return Ok(Loaded { table, info });
        }
        ensure!(
            !text.is_empty(),
            "Could not read {} as a source: couldn't parse header.",
            path.display()
        );
        self.delimited(&text, &ext, info, preview, budget)
    }
}

pub fn repair(columns: &mut [Column], warnings: &mut Vec<String>) {
    let mut names = HashSet::new();
    for (index, column) in columns.iter_mut().enumerate() {
        let n = index + 1;
        let name = &mut column.name;
        if name.trim().is_empty() {
            *name = format!("C{n}");
            warnings.push(format!(
                "column {n} had a blank header, renamed to \u{60}{name}\u{60}"
            ));
        }
        if !names.insert(name.clone()) {
            let mut suffix = 1;
            while !names.insert(format!("{name}_{suffix}")) {
                suffix += 1;
            }
            let next = format!("{name}_{suffix}");
            warnings.push(format!("column {n} header \u{60}{name}\u{60} duplicates an earlier column, renamed to \u{60}{next}\u{60}"));
            *name = next;
        }
    }
}

fn from_rows(rows: Vec<Row>, header: bool, warnings: &mut Vec<String>) -> Result<Table> {
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    ensure!(
        (1..=MAX_COLUMNS).contains(&count) && rows.len() <= MAX_ROWS + usize::from(header),
        "Empty input or data exceeds size limits"
    );
    let mut rows = rows.into_iter();
    let first = if header {
        rows.next().unwrap_or_default()
    } else {
        vec![]
    };
    let mut cols = (0..count)
        .map(|i| {
            let name = if header {
                first.get(i).and_then(Clone::clone).unwrap_or_default()
            } else {
                format!("C{}", i + 1)
            };
            Column::new(name, "text")
        })
        .collect::<Vec<_>>();
    repair(&mut cols, warnings);
    let mut table = Table::new(cols)?;
    let mut uneven = false;
    for mut row in rows {
        if row.len() != count {
            uneven = true;
            row.resize(count, None);
        }
        table.push(row)?;
    }
    if uneven {
        warnings.push("Short rows were padded with nulls".into());
    }
    types::infer(&mut table);
    Ok(table)
}

pub(crate) fn duck_result(text: &str, null: String, budget: &Budget) -> Result<Table> {
    let fmt = Format {
        value_separator: ",".into(),
        record_separator: "\n".into(),
        quote: "\"".into(),
        quote_escape: Some("\"\"".into()),
        null_text: null,
        trim_whitespace: false,
    };
    let rows = fmt.parse(text, false, budget)?;
    from_rows(rows, true, &mut vec![])
}

impl Source {
    pub async fn load(self, p: Project, budget: Budget) -> Result<Loaded> {
        self.inspect(p, Preview::Complete, budget).await
    }

    pub async fn inspect(self, p: Project, preview: Preview, budget: Budget) -> Result<Loaded> {
        if self
            .file_path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("parquet"))
        {
            ensure!(
                self.first_column_is_header.is_none(),
                "firstColumnIsHeader is supported for delimited text only"
            );
            let path = self.file_path;
            let name = path
                .file_name()
                .and_then(|v| v.to_str())
                .context("Invalid file name")?
                .to_owned();
            let bytes = tokio::task::spawn_blocking(move || source_bytes(&p, &path)).await??;
            return Ok(Loaded {
                table: crate::duckdb::parquet(bytes, &budget).await?,
                info: FileInfo {
                    source_name: name,
                    loader_id: Some("Parquet"),
                    ..Default::default()
                },
            });
        }
        tokio::task::spawn_blocking(move || self.load_local(&p, preview, &budget)).await?
    }
}
