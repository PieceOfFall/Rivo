use super::{Mappings, Path};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Lines, Position, Project};
use rivo_java::{Definition, Snapshot, SymbolId};
use serde_json::{Value, json};
use std::collections::BTreeMap;

impl Path {
    fn detail(&self, db: &Snapshot) -> Value {
        let segments = self
            .steps
            .iter()
            .map(|step| {
                let mut item = db.describe_definition(step.definition);
                item["property"] = json!(step.name);
                item
            })
            .collect::<Vec<_>>();
        json!({"path":self.text,"resolved":self.resolved,"segments":segments})
    }
}

impl Mappings {
    pub fn query(
        &self,
        db: &Snapshot,
        target: Option<SymbolId>,
        offset: usize,
        limit: usize,
        budget: &Budget,
    ) -> Result<Value> {
        ensure!((1..=200).contains(&limit), "limit must be in 1..=200");
        let mut items = vec![];
        let mut total = 0;
        for row in &self.rows {
            budget.check()?;
            if let Some(target) = target
                && target != row.method
                && Some(target) != db.owner_type(row.method)
                && !row
                    .steps()
                    .any(|(step, _)| step.definition.symbol == target)
            {
                continue;
            }
            total += 1;
            if total <= offset || items.len() >= limit {
                continue;
            }
            items.push(json!({
                "method":db.describe(row.method),"update":row.update,"rule":row.rule,
                "source":row.source.as_ref().map(|p|p.detail(db)),"target":row.target.detail(db),
                "partial":self.partial.contains(&row.method)
            }));
        }
        let next = offset.saturating_add(items.len());
        let partial = self
            .partial
            .iter()
            .take(50)
            .map(|&id| db.signature(id))
            .collect::<Vec<_>>();
        let value = json!({"total":total,"nextOffset":(next<total).then_some(next),"items":items,
            "partialMethods":partial,"partialMethodCount":self.partial.len(),"resolution":"source"});
        ensure!(
            serde_json::to_vec(&value)?.len() <= 4 * 1024 * 1024,
            "Reduce the mapping page size"
        );
        Ok(value)
    }

    pub fn references(
        &self,
        p: &Project,
        db: &Snapshot,
        target: Definition,
        offset: usize,
        limit: usize,
        budget: &Budget,
    ) -> Result<(usize, Vec<Value>)> {
        let mut files = BTreeMap::new();
        let mut count = 0;
        for (method, step, kind) in self.links(target) {
            let Some(range) = &step.range else {
                continue;
            };
            if count >= offset && count - offset < limit {
                files
                    .entry(method.file)
                    .or_insert_with(Vec::new)
                    .push((method, kind, range, &step.name));
            }
            count += 1;
        }
        let mut rows = vec![];
        for (file, entries) in files {
            budget.check()?;
            let text = db.files[file as usize].checked_text(p)?;
            let lines = Lines::new(&text);
            for (method, kind, range, key) in entries {
                ensure!(
                    text.get(range.clone()) == Some(key.as_str()),
                    "Invalid MapStruct source location"
                );
                let at = lines.position(range.start)?;
                let to = lines.position(range.end)?;
                rows.push(json!({"filePath":db.path(file),"kind":kind,"enclosingSymbol":db.signature(method),
                    "startLine":at.line,"startColumn":at.column,"endLine":to.line,"endColumn":to.column}));
            }
        }
        Ok((count, rows))
    }

    pub fn at(
        &self,
        p: &Project,
        db: &Snapshot,
        path: &str,
        line: usize,
        column: usize,
    ) -> Result<Option<Definition>> {
        let Ok(file) = db.file(path) else {
            return Ok(None);
        };
        let mut matches = self
            .rows
            .iter()
            .filter(|r| r.method.file == file)
            .peekable();
        if matches.peek().is_none() {
            return Ok(None);
        }
        let text = db.files[file as usize].checked_text(p)?;
        let Ok(at) = Lines::new(&text).offset(Position { line, column }) else {
            return Ok(None);
        };
        Ok(matches.flat_map(|row| row.steps()).find_map(|(step, _)| {
            let range = step.range.as_ref()?;
            (range.contains(&at) && text.get(range.clone()) == Some(step.name.as_str()))
                .then_some(step.definition)
        }))
    }
}
