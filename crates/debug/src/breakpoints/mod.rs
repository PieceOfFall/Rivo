//! Project-scoped breakpoint definitions and atomic updates. An initial IDE
//! workspace is imported once. All later changes live in Rivo's cache.
mod edit;
pub(crate) mod model;
pub(crate) mod source;
mod store;

use anyhow::{Result, ensure};
use model::Site;
use rivo_core::{Budget, Project, slash};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

pub enum View {
    All,
    Methods,
    Exceptions,
}

#[derive(Clone)]
pub struct Breakpoints {
    project: Project,
    generation: Arc<AtomicU64>,
}

impl Breakpoints {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub(crate) fn active(&self) -> Result<Vec<model::Entry>> {
        Ok(store::Catalog::load(&self.project)?
            .entries
            .into_iter()
            .filter(|e| e.options.enabled)
            .collect())
    }

    pub(crate) fn remove_temporary(&self, entry: &model::Entry) -> Result<()> {
        store::write(&self.project, &Budget::seconds(2), |catalog| {
            catalog
                .entries
                .retain(|e| e.id != entry.id || !e.options.temporary || !e.site.same(&entry.site));
            Ok(())
        })?;
        self.generation.fetch_add(1, Ordering::Release);
        Ok(())
    }

    pub fn list(&self, view: View, file: Option<&str>) -> Result<Value> {
        let file = file
            .map(|raw| self.project.resolve_uri(raw).map(|v| slash(&v)))
            .transpose()?;
        let catalog = store::Catalog::load(&self.project)?;
        let mut rows = vec![];
        let mut enabled = 0;
        for entry in &catalog.entries {
            match view {
                View::Methods if !matches!(entry.site, Site::Method { .. }) => continue,
                View::Exceptions if !matches!(entry.site, Site::Exception { .. }) => continue,
                _ => {}
            }
            if let Some(file) = &file
                && !matches!(&entry.site,Site::Line{path,..} if path==file)
            {
                continue;
            }
            enabled += usize::from(entry.options.enabled);
            rows.push(entry.render(!matches!(view, View::All), 0));
        }
        Ok(json!({"breakpoints":rows,"totalCount":rows.len(),"enabledCount":enabled}))
    }

    pub fn batch(&self, items: &[Value], remove: bool, budget: &Budget) -> Result<Value> {
        ensure!(!items.is_empty(), "Provide at least one breakpoint.");
        ensure!(items.len() <= 50, "Provide at most 50 breakpoints.");
        let result = store::write(&self.project, budget, |catalog| {
            let mut results = Vec::with_capacity(items.len());
            for (index, args) in items.iter().enumerate() {
                budget.check()?;
                let result = if remove {
                    edit::remove(&self.project, catalog, args)
                } else {
                    edit::set(&self.project, catalog, args, budget)
                };
                let mut row=result.unwrap_or_else(|e|{
                    if remove{json!({"success":false,"error":e.to_string(),"removed":false,"removedCount":0})}
                    else{json!({"success":false,"error":e.to_string()})}
                });
                row["index"] = json!(index);
                results.push(row);
            }
            Ok(json!({"results":results,"totalBreakpoints":catalog.entries.len()}))
        })?;
        self.generation.fetch_add(1, Ordering::Release);
        Ok(result)
    }

    pub fn special(&self, args: &Value, method: bool, budget: &Budget) -> Result<Value> {
        let site = edit::special_site(args, method)?;
        let options = edit::options(args)?;
        let result = store::write(&self.project, budget, |catalog| {
            let (b, created) = catalog.upsert(None, site, options)?;
            let mut row =
                json!({"breakpointId":b.id,"created":created,"breakpoint":b.render(true,0)});
            row["totalBreakpoints"] = json!(catalog.entries.len());
            Ok(row)
        })?;
        self.generation.fetch_add(1, Ordering::Release);
        Ok(result)
    }
}
