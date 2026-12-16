//! Data interchange reuses the result cache. Imported file snapshots live
//! only for the result lifetime and are never reopened by a client-supplied id.
mod cross;
pub(super) mod import;
use crate::{Database, ImportFile, results::Origin};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_data::input;
use serde_json::{Value, json};

impl Database {
    pub async fn inspect_file(
        &self,
        source: ImportFile,
        limit: usize,
        enhanced: bool,
        budget: &Budget,
    ) -> Result<Value> {
        let _permit = tokio::select! {
            r=self.permits.acquire()=>r?,
            _=budget.cancel.cancelled()=>anyhow::bail!("Request cancelled"),
            _=tokio::time::sleep(budget.remaining())=>anyhow::bail!("File inspection timed out")
        };
        let auto_detected = source.csv_format.is_none();
        let mut loaded = if enhanced {
            source.load(self.project.clone(), budget.clone()).await?
        } else {
            source
                .inspect(self.project.clone(), input::Preview::Idea, budget.clone())
                .await?
        };
        if !enhanced {
            loaded.info.idea_preview(auto_detected);
        }
        // Keep all rows for import. The strict reinspection window contains
        // at least the first 1000 rows or the original sample, if larger.
        let window = if enhanced {
            loaded.table.rows.len()
        } else {
            limit.max(1000)
        };
        let mut response = loaded.info.report(&loaded.table, "", limit)?;
        budget.check()?;
        let set = self
            .results
            .store(loaded.table, Origin::File(Box::new(loaded.info)), window)?;
        response["resultSet"]["resultSetId"] = json!(set.id);
        Ok(response)
    }

    pub fn inspect_query(&self, id: &str, limit: usize) -> Result<Value> {
        let set = self.results.get(id).map_err(|_| {
            anyhow::anyhow!("Unknown source id \u{60}{id}\u{60}: this project never issued it.")
        })?;
        if let Origin::File(info) = &set.origin {
            return info.report(&set.table, &set.id, limit.min(set.page_size));
        }
        ensure!(
            matches!(&set.origin, Origin::Query { .. }) && set.table.read_only,
            "Expected a read-only query"
        );
        let mut warnings = Vec::new();
        let mut columns = set.table.columns.clone();
        input::repair(&mut columns, &mut warnings);
        let mut data = input::samples(&set.table, &set.id, limit)?;
        for (i, c) in columns.iter().enumerate() {
            data["columns"][i]["name"] = json!(c.name);
        }
        Ok(
            json!({"sourceName":"Query result","firstRowIsHeader":false,"resultSet":data,"warnings":warnings}),
        )
    }
}

impl Database {
    pub fn export(&self, request: crate::Export, budget: &Budget) -> Result<Value> {
        let set = self.results.query(&request.result_set_id).map_err(|_| {
            anyhow::anyhow!(
                "Query result set with id {} was not found",
                request.result_set_id
            )
        })?;
        let sql = match &set.origin {
            Origin::Query { query, .. } => Some(query.query_text.as_str()),
            Origin::Cross { text } => Some(text.as_str()),
            Origin::Command => None,
            Origin::File(_) => anyhow::bail!("Export expects a query result"),
        };
        let rendered = rivo_data::output::render(&request, &set.table, set.page_size, sql, budget)?;
        let mut stem = request.file_name;
        ensure!(
            !stem.trim().is_empty() && stem.trim() == stem && !stem.contains(['.', '/', '\\']),
            "Expected a bare file name"
        );
        if request.preview {
            stem.push_str("_preview");
        }
        let path =
            self.project
                .create_export(&stem, rendered.extension, &rendered.bytes, budget)?;
        Ok(json!({"filePath":path,"rowCount":rendered.row_count,"preview":request.preview}))
    }
}
