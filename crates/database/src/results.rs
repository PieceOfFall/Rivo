//! Immutable, bounded query pages. Fetching a page never repeats the SQL.
use crate::Query;
use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use rivo_db_core::Table;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub const DEFAULT_PAGE: usize = 500;
const CACHE_LIMIT: usize = 48 * 1024 * 1024;
const PAGE_LIMIT: usize = 2 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(15 * 60);

pub(crate) enum Origin {
    Query { query: Query, revision: String },
    File(Box<rivo_data::input::FileInfo>),
    Cross { text: String },
    Command,
}

pub(crate) struct ResultSet {
    pub id: String,
    pub table: Table,
    pub origin: Origin,
    pub page_size: usize,
    created: Instant,
    bytes: usize,
}

#[derive(Default)]
pub(crate) struct Results(Mutex<VecDeque<Arc<ResultSet>>>);

impl Results {
    pub fn store(&self, table: Table, origin: Origin, page_size: usize) -> Result<Arc<ResultSet>> {
        let metadata = match &origin {
            Origin::Query { query, revision } => {
                query.query_text.capacity()
                    + query.connection_id.capacity()
                    + query.database_name.capacity()
                    + query.schema_name.capacity()
                    + revision.capacity()
            }
            Origin::Cross { text } => text.capacity(),
            Origin::Command => 0,
            Origin::File(info) => info.bytes(),
        };
        let bytes = table.bytes() + metadata + size_of::<ResultSet>();
        ensure!(bytes <= CACHE_LIMIT, "Result exceeds the cache limit");
        let prefix = if matches!(&origin, Origin::File(_)) {
            "fr"
        } else {
            "qr"
        };
        let id = format!("{prefix}_{}", Uuid::new_v4().simple());
        let result = Arc::new(ResultSet {
            id,
            table,
            origin,
            page_size,
            created: Instant::now(),
            bytes,
        });
        let mut items = self.0.lock();
        items.push_front(result.clone());
        let mut size = items.iter().map(|v| v.bytes).sum::<usize>();
        while items.len() > 24 || size > CACHE_LIMIT {
            let Some(old) = items.pop_back() else { break };
            size = size.saturating_sub(old.bytes);
        }
        Ok(result)
    }
    pub fn query(&self, id: &str) -> Result<Arc<ResultSet>> {
        let result = self.get(id)?;
        ensure!(
            !matches!(result.origin, Origin::File(_)),
            "Query result set was not found"
        );
        Ok(result)
    }
    pub fn expire(&self) {
        self.0.lock().retain(|r| r.created.elapsed() < TTL);
    }
    pub fn get(&self, id: &str) -> Result<Arc<ResultSet>> {
        self.0
            .lock()
            .iter()
            .find(|r| r.id == id && r.created.elapsed() < TTL)
            .cloned()
            .context("Query result set was not found")
    }
    pub fn fetch(&self, id: &str, offset: i64, page_size: Option<usize>) -> Value {
        match self.query(id).and_then(|r| {
            let offset =
                usize::try_from(offset).context("offset must be a non-negative integer")?;
            r.page(offset, page_size)
        }) {
            Ok(v) => v,
            Err(e) => failure(
                id,
                &format!("Attempt to fetch query result has failed: {e}"),
            ),
        }
    }
}

pub(crate) fn failure(id: &str, error: &str) -> Value {
    json!({"resultSetId":id,"hasNext":false,"errorMessage":error})
}

pub(crate) fn csv_row<'a>(out: &mut String, fields: impl IntoIterator<Item = &'a str>, sep: char) {
    for (i, value) in fields.into_iter().enumerate() {
        if i > 0 {
            out.push(sep);
        }
        if value.contains([sep, '\n', '\r', '"']) {
            out.push('"');
            out.push_str(&value.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(value);
        }
    }
    out.push('\n');
}

impl ResultSet {
    pub fn page(&self, offset: usize, page_size: Option<usize>) -> Result<Value> {
        let limit = page_size.unwrap_or(self.page_size);
        ensure!(
            (1..=10_000).contains(&limit),
            "Page size must be in 1..=10000"
        );
        let mut text = String::new();
        if let Some(n) = self.table.affected {
            text = format!("{n} row(s) affected");
        } else if !self.table.columns.is_empty() {
            csv_row(
                &mut text,
                self.table.columns.iter().map(|c| c.name.as_str()),
                ',',
            );
        }
        let mut end = offset;
        for row in self.table.rows.iter().skip(offset).take(limit) {
            let prev = text.len();
            csv_row(
                &mut text,
                row.iter().map(|v| v.as_deref().unwrap_or("NULL")),
                ',',
            );
            if text.len() > PAGE_LIMIT {
                ensure!(
                    end > offset,
                    "A single row exceeds the 2 MiB response limit"
                );
                text.truncate(prev);
                break;
            }
            end += 1;
        }
        if text.ends_with('\n') {
            text.pop();
        }
        let more = end < self.table.rows.len();
        let mut response = json!({"resultSetId":self.id,"text":text,"hasNext":more});
        if more {
            response["nextOffset"] = json!(end);
        }
        Ok(response)
    }
}
