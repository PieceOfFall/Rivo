use crate::{Column, Table};
use anyhow::{Context, Result};
use rivo_core::Budget;
use serde_json::Value;
use std::collections::HashMap;

pub(super) fn read(text: &str, lines: bool, budget: &Budget) -> Result<Table> {
    let mut table = Table::new(Vec::new())?;
    let mut keys = HashMap::new();
    let mut add = |v: Value| -> Result<()> {
        budget.check()?;
        let object = v.as_object().context("Expected JSON objects")?;
        let mut row = vec![None; table.columns.len()];
        for (name, value) in object {
            let idx = if let Some(index) = keys.get(name) {
                *index
            } else {
                let index = table.add_column(Column::new(name, "text"))?;
                keys.insert(name.clone(), index);
                row.push(None);
                index
            };
            row[idx] = match value {
                Value::Null => None,
                Value::String(s) => Some(s.clone()),
                other => Some(other.to_string()),
            };
        }
        table.push(row)
    };
    if lines {
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            add(serde_json::from_str(line)?)?;
        }
    } else {
        match serde_json::from_str(text)? {
            Value::Array(rows) => {
                for v in rows {
                    add(v)?;
                }
            }
            obj => add(obj)?,
        }
    }
    super::types::infer(&mut table);
    Ok(table)
}
