use super::{Snapshot, Statements, SymbolId};
use crate::mybatis::Mapper;
use anyhow::Result;
use rivo_core::{Budget, Project, slash};
use serde_json::json;
use std::collections::BTreeMap;

impl Statements {
    pub(super) fn xml(
        &mut self,
        p: &Project,
        db: &Snapshot,
        owners: &BTreeMap<String, Vec<SymbolId>>,
        limit: usize,
        budget: &Budget,
    ) -> Result<()> {
        let mut examined = 0;
        let mut bytes = 0;
        for entry in p.walk(false) {
            budget.check()?;
            let entry = entry?;
            if !entry.file_type().is_some_and(|t| t.is_file())
                || !entry.path().extension().is_some_and(|e| e == "xml")
            {
                continue;
            }
            if examined >= 4096 || bytes >= 64 * 1024 * 1024 || self.warnings.len() >= 32 {
                self.truncated = true;
                break;
            }
            examined += 1;
            let path = slash(entry.path().strip_prefix(p.root())?);
            let Ok(text) = p.text(&path) else {
                self.warnings.push(format!("Cannot read {path}"));
                continue;
            };
            bytes += text.len();
            if !text.contains("<mapper") {
                continue;
            }
            let mapper = match Mapper::parse(&text, budget) {
                Ok(Some(mapper)) => mapper,
                Ok(None) => continue,
                Err(e) => {
                    self.warnings.push(format!("{path}: {e}"));
                    continue;
                }
            };
            let Some(ids) = owners.get(&mapper.namespace.text) else {
                continue;
            };
            for &id in ids {
                budget.check()?;
                let name = &db.symbol(id).name;
                let Some(stmt) = mapper.statements.iter().find(|s| s.id == *name) else {
                    continue;
                };
                if mapper.statements.iter().filter(|s| s.id == *name).count() > 1 {
                    self.warnings
                        .push(format!("Multiple variants of {name} in {path}"));
                    continue;
                }
                let Some(sql) = mapper.statement_sql(name, &text)? else {
                    continue;
                };
                let line = text[..stmt.content.start]
                    .bytes()
                    .filter(|&c| c == b'\n')
                    .count()
                    + 1;
                let info = json!({"symbol":db.signature(id),"origin":"MyBatis","operation":stmt.operation,"language":"sql",
                    "filePath":path,"line":line,"namespace":mapper.namespace.text,
                    "resultMap":stmt.result_map,"resultType":stmt.result_type});
                self.add(id, info, &sql, limit);
            }
        }
        Ok(())
    }
}
