//! Bounded method-level runs. Callers choose the methods, never arbitrary
//! build goals. Existing reports are retained but cannot certify a new run.
mod launch;
mod reports;
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_project::{Module, ProjectModel};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Debug, Clone)]
pub struct Method {
    pub class: String,
    pub method: String,
    pub file_path: String,
    pub line: u32,
}

impl Method {
    fn key(&self) -> String {
        format!("{}#{}", self.class, self.method)
    }
    fn validate(&self) -> Result<()> {
        let valid = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
        };
        ensure!(
            self.class.len() + self.method.len() <= 512
                && self.class.split('.').all(valid)
                && (valid(&self.method)
                    || (self.method.contains(' ')
                        && self.method.split_whitespace().all(valid)
                        && self.method.chars().all(|c| !c.is_whitespace() || c == ' ')
                        && self.method.trim() == self.method
                        && !self.method.is_empty())),
            "Test class or method cannot be represented by an exact selector"
        );
        Ok(())
    }
}
struct Group<'a> {
    module: &'a Module,
    methods: BTreeMap<String, &'a Method>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    module: String,
    exit_code: Option<i32>,
    selectors: Vec<String>,
    reports: usize,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    status: &'static str,
    selected: usize,
    executed: usize,
    passed: usize,
    failed: usize,
    skipped: usize,
    missing: Vec<String>,
    unexpected: usize,
    batches: Vec<Batch>,
    cases: Vec<reports::Case>,
}

pub async fn execute(
    p: &Project,
    model: &ProjectModel,
    methods: &[Method],
    budget: &Budget,
) -> Result<Summary> {
    ensure!(methods.len() <= 200, "At most 200 test methods per run");
    let mut result = Summary {
        selected: methods.len(),
        status: "noTests",
        ..Default::default()
    };
    let mut groups = BTreeMap::new();
    let mut arg_bytes = 0;
    for method in methods {
        budget.check()?;
        method.validate()?;
        let module = model
            .module_for(Path::new(&p.relative(&method.file_path)?))
            .context("No module for test")?;
        let group = groups.entry(&module.dir).or_insert_with(|| Group {
            module,
            methods: BTreeMap::new(),
        });
        let key = method.key();
        arg_bytes += key.len() + 1;
        ensure!(
            group.methods.insert(key, method).is_none(),
            "Overloaded tests need distinct selectors"
        );
    }
    ensure!(
        groups.len() <= 32 && arg_bytes <= 24 * 1024,
        "Too many modules or selector bytes"
    );
    for group in groups.values() {
        launch::check(model.system, group)?;
    }
    if groups.is_empty() {
        return Ok(result);
    }
    let mut build_failed = false;
    for group in groups.values() {
        budget.check()?;
        let plan = launch::prepare(p, model, group, budget).await?;
        let before = reports::files(&plan.reports, &plan.dir, budget)?;
        let output = rivo_process::run(plan.command, budget, 256 * 1024).await?;
        budget.check()?;
        ensure!(!output.timed_out, "Test runner timed out");
        build_failed |= !output.success();
        let mut missing = group.methods.keys().cloned().collect::<BTreeSet<_>>();
        let mut count = 0;
        let mut remaining = 32 * 1024 * 1024;
        for (path, stamp) in reports::files(&plan.reports, &plan.dir, budget)? {
            if before.get(&path) == Some(&stamp) {
                continue;
            }
            let bytes = plan.reports.bytes(&path, remaining.min(8 * 1024 * 1024))?;
            remaining -= bytes.len() as u64;
            reports::collect(&bytes, group, &mut result, &mut missing, budget)?;
            count += 1;
        }
        result.missing.extend(missing);
        result.batches.push(Batch {
            module: group.module.name.clone(),
            exit_code: output.code,
            selectors: group.methods.keys().cloned().collect(),
            reports: count,
        });
    }
    result.executed = result.passed + result.failed;
    result.status = if build_failed || result.failed > 0 {
        "failed"
    } else if !result.missing.is_empty()
        || result.unexpected > 0
        || result.skipped > 0
        || result.executed == 0
    {
        "incomplete"
    } else {
        "passed"
    };
    ensure!(
        serde_json::to_vec(&result)?.len() <= 3 * 1024 * 1024,
        "Too many test results. Narrow the selection"
    );
    Ok(result)
}
