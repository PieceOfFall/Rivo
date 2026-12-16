//! Bind Java/Kotlin declarations to non-executing SQL templates.
mod mapper;
pub mod mapping;
mod relations;
mod template;
pub use relations::describe;

use crate::annotations::{short, strings};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{Snapshot, SymbolId};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct Statements {
    pub by_method: BTreeMap<SymbolId, Vec<Value>>,
    pub warnings: Vec<String>,
    pub truncated: bool,
    bytes: usize,
}

impl Statements {
    pub fn collect(
        p: &Project,
        db: &Snapshot,
        symbols: &BTreeSet<SymbolId>,
        limit: usize,
        budget: &Budget,
    ) -> Result<Self> {
        let mut output = Self::default();
        let mut owners = BTreeMap::<String, Vec<SymbolId>>::new();
        for &id in symbols {
            budget.check()?;
            let s = db.symbol(id);
            let Some(owner) = db.owner_type(id) else {
                continue;
            };
            if !s.kind.callable() {
                continue;
            }
            owners.entry(db.fqn(owner)).or_default().push(id);
            for a in &s.annotations {
                let origin = short(&a.name);
                if !matches!(
                    origin,
                    "Select" | "Update" | "Delete" | "Insert" | "Query" | "NativeQuery"
                ) {
                    continue;
                }
                let text = strings(a, &["value"]).join(" ");
                if text.is_empty() {
                    continue;
                }
                let imported = crate::annotations::imported(db.unit(id.file), &a.name);
                if imported.starts_with("org.springframework.data.mongodb.") {
                    continue;
                }
                let jpql = origin == "Query"
                    && imported.contains(".jpa.")
                    && !crate::annotations::entries(a, &["nativeQuery"]).any(|s| s == "true");
                let language = if jpql { "jpql" } else { "sql" };
                let info = json!({"symbol":db.signature(id),"origin":origin,"filePath":db.path(id.file),"language":language,
                    "line":a.at.line,"operation":origin.to_ascii_lowercase()});
                output.add(id, info, &text, limit);
            }
        }
        if !owners.is_empty() {
            output.xml(p, db, &owners, limit, budget)?;
        }
        Ok(output)
    }

    fn add(&mut self, id: SymbolId, mut item: Value, text: &str, limit: usize) {
        if self.bytes >= 2 * 1024 * 1024 {
            self.truncated = true;
            return;
        }
        let n = text
            .char_indices()
            .nth(limit)
            .map_or(text.len(), |(i, _)| i);
        let shown = &text[..n];
        self.bytes += shown.len() + 256;
        item["text"] = json!(shown);
        item["truncated"] = json!(n < text.len());
        item["dynamic"] = json!(
            [
                "<if", "<when", "<choose", "<foreach", "<trim", "<where", "<set", "<bind", "${"
            ]
            .iter()
            .any(|tag| text.contains(tag))
        );
        self.by_method.entry(id).or_default().push(item);
    }
}
