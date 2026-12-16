use crate::Row;
use anyhow::{Context, Result, ensure};
use calamine::{Data, Reader, Xls, Xlsx};
use rivo_core::Budget;
use rivo_db_core::{MAX_COLUMNS, MAX_ROWS};
use std::io::Cursor;

pub(super) fn read(data: &[u8], extension: &str, budget: &Budget) -> Result<Vec<Row>> {
    let mut rows = Vec::<Row>::new();
    if extension == "xlsx" {
        let mut archive = zip::ZipArchive::new(Cursor::new(data))?;
        ensure!(archive.len() <= 4096, "Too many Excel archive entries");
        let mut total = 0u64;
        for i in 0..archive.len() {
            budget.check()?;
            total = total.saturating_add(archive.by_index(i)?.size());
            ensure!(
                total <= 48 * 1024 * 1024,
                "Expanded spreadsheet exceeds 48 MiB"
            );
        }
        let mut workbook = Xlsx::new(Cursor::new(data))?;
        let name = workbook
            .sheet_names()
            .into_iter()
            .next()
            .context("Missing first worksheet")?;
        let mut sheet = workbook.worksheet_cells_reader(&name)?;
        let (mut width, mut bytes) = (0, 0);
        while let Some(cell) = sheet.next_cell()? {
            budget.check()?;
            let (r, c) = cell.get_position();
            let (r, c) = (r as usize, c as usize);
            width = width.max(c + 1);
            ensure!(
                r <= MAX_ROWS && c < MAX_COLUMNS && (r + 1).max(rows.len()) * width <= 700_000,
                "Spreadsheet dimensions exceed input limits"
            );
            if r >= rows.len() {
                rows.resize_with(r + 1, Vec::new);
            }
            if c >= rows[r].len() {
                rows[r].resize(c + 1, None);
            }
            let data = Data::from(cell.get_value().clone());
            if !matches!(data, Data::Empty) {
                let value = data.to_string();
                bytes += value.len();
                ensure!(
                    bytes <= 16 * 1024 * 1024,
                    "Spreadsheet values exceed 16 MiB"
                );
                rows[r][c] = Some(value);
            }
        }
    } else {
        let mut book = Xls::new(Cursor::new(data))?;
        let sheet = book
            .worksheet_range_at(0)
            .context("Missing first worksheet")??;
        ensure!(
            sheet.height() <= MAX_ROWS + 1
                && sheet.width() <= MAX_COLUMNS
                && sheet.get_size().0.saturating_mul(sheet.get_size().1) <= 700_000,
            "Spreadsheet dimensions exceed input limits"
        );
        for row in sheet.rows() {
            budget.check()?;
            rows.push(
                row.iter()
                    .map(|v| (!matches!(v, Data::Empty)).then(|| v.to_string()))
                    .collect(),
            );
        }
    }
    Ok(rows)
}
