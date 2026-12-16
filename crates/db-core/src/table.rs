//! A common tabular representation with explicit nulls. Keep the effective
//! limit on the whole grid, including per-cell overhead and column headers.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub type Cell = Option<String>;
pub type Row = Vec<Cell>;
pub const MAX_ROWS: usize = 100_000;
pub const MAX_COLUMNS: usize = 1024;
pub const MAX_TABLE_BYTES: usize = 16 * 1024 * 1024;
const MAX_CELL: usize = 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub name: String,
    pub type_name: String,
}
impl Column {
    pub fn new(name: impl Into<String>, kind: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            type_name: kind.into(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<Row>,
    pub affected: Option<u64>,
    pub read_only: bool,
    size: usize,
}

impl Table {
    pub fn new(columns: Vec<Column>) -> Result<Self> {
        ensure!(columns.len() <= MAX_COLUMNS, "Too many result columns");
        let size = columns
            .iter()
            .map(|c| c.name.len() + c.type_name.len() + size_of::<Column>())
            .sum::<usize>();
        ensure!(size <= MAX_CELL, "Column names exceed the result limit");
        Ok(Self {
            columns,
            read_only: true,
            size,
            ..Self::default()
        })
    }
    pub fn changed(affected: u64) -> Self {
        Self {
            affected: Some(affected),
            ..Self::default()
        }
    }
    pub fn bytes(&self) -> usize {
        self.size
    }
    pub fn push(&mut self, row: Row) -> Result<()> {
        ensure!(
            row.len() == self.columns.len(),
            "Result row width does not match column count"
        );
        ensure!(
            self.rows.len() < MAX_ROWS,
            "Too many rows. Use a filter or LIMIT"
        );
        let mut cost = size_of::<Row>() + row.len() * size_of::<Cell>();
        for value in row.iter().flatten() {
            ensure!(
                value.len() <= MAX_CELL,
                "Result contains a value larger than 1 MiB"
            );
            cost += value.len();
        }
        ensure!(
            self.size + cost <= MAX_TABLE_BYTES,
            "Result exceeds 16 MiB. Use a filter or LIMIT"
        );
        self.size += cost;
        self.rows.push(row);
        Ok(())
    }

    /// Return bytes as text if possible. Preserve binary values losslessly.
    pub fn text(data: &[u8]) -> String {
        if let Ok(s) = std::str::from_utf8(data)
            && !s.contains('\0')
        {
            return s.to_owned();
        }
        const HEX: &[u8] = b"0123456789abcdef";
        let mut s = String::with_capacity(2 + 2 * data.len());
        s.push_str("0x");
        for b in data {
            s.push(HEX[(b >> 4) as usize] as char);
            s.push(HEX[(b & 15) as usize] as char);
        }
        s
    }
}

impl Table {
    /// Semi-structured sources may introduce new columns late in the stream.
    pub fn add_column(&mut self, column: Column) -> Result<usize> {
        let cost = size_of::<Column>()
            + column.name.len()
            + column.type_name.len()
            + self.rows.len() * size_of::<Cell>();
        ensure!(
            self.columns.len() < MAX_COLUMNS && self.size + cost <= MAX_TABLE_BYTES,
            "Result has too many fields"
        );
        let index = self.columns.len();
        self.columns.push(column);
        for row in &mut self.rows {
            row.push(None);
        }
        self.size += cost;
        Ok(index)
    }
}
