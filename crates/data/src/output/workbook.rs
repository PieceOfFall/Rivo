use super::Grid;
use anyhow::Result;
use rivo_core::Budget;
use rust_xlsxwriter::Workbook;
use serde_json::Value;

pub(super) fn write(g: &Grid, query: Option<&str>, budget: &Budget) -> Result<Vec<u8>> {
    let mut book = Workbook::new();
    let ws = book.add_worksheet().set_name("Results")?;
    for c in 0..g.width() {
        ws.write_string(0, c as u16, g.name(c))?;
    }
    for row in 0..g.height() {
        budget.check()?;
        let r = row as u32 + 1;
        for col in 0..g.width() {
            let c = col as u16;
            let Some(text) = g.cell(row, col) else {
                continue;
            };
            match g.typed(row, col) {
                Value::Bool(value) => {
                    ws.write_boolean(r, c, value)?;
                }
                Value::Number(n) if text.len() <= 15 && n.as_f64().is_some() => {
                    ws.write_number(r, c, n.as_f64().unwrap())?;
                }
                // Write untrusted text as a literal, including values beginning with '='.
                _ => {
                    ws.write_string(r, c, text)?;
                }
            }
        }
    }
    if let Some(sql) = query {
        let queries = book.add_worksheet().set_name("Query")?;
        for (n, line) in sql.lines().enumerate() {
            queries.write_string(n as u32, 0, line)?;
        }
    }
    budget.check()?;
    Ok(book.save_to_buffer()?)
}
