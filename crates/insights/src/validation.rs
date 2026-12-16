//! A validation result only applies to the selected revision. Never roll
//! back edits made by the build or an external editor during validation.
use anyhow::{Result, ensure};
use rivo_core::{Budget, MAX_FILE_BYTES, Project};
use rivo_inspect::{Analyzer, Severity};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Default)]
pub struct Revision(BTreeMap<String, blake3::Hash>);
impl Revision {
    pub fn capture(
        p: &Project,
        db: &rivo_java::Snapshot,
        paths: &BTreeSet<String>,
        budget: &Budget,
    ) -> Result<Self> {
        let mut versions = BTreeMap::new();
        let mut bytes = 0;
        for path in paths {
            budget.check()?;
            if let Ok(file) = db.file(path) {
                // Use the revision that selected tests, even if an editor
                // has replaced the file since impact analysis started.
                let source = &db.files[file as usize];
                bytes += source.bytes;
                versions.insert(path.clone(), blake3::Hash::from(source.unit.hash));
            } else if let Ok(data) = p.bytes(path, MAX_FILE_BYTES) {
                bytes += data.len() as u64;
                versions.insert(path.clone(), blake3::hash(&data));
            }
            ensure!(bytes <= 256 * 1024 * 1024, "Change set exceeds 256 MiB");
        }
        Ok(Self(versions))
    }
    pub fn changed(&self, p: &Project, budget: &Budget) -> Result<Vec<String>> {
        let mut stale = Vec::new();
        for (path, hash) in &self.0 {
            budget.check()?;
            if !p
                .bytes(path, MAX_FILE_BYTES)
                .is_ok_and(|data| blake3::hash(&data) == *hash)
            {
                stale.push(path.clone());
            }
        }
        Ok(stale)
    }
}

pub fn inspect(
    analyzer: &mut Analyzer<'_>,
    paths: &BTreeSet<String>,
    limit: usize,
    budget: &Budget,
) -> Result<Value> {
    ensure!((1..=500).contains(&limit), "maxIssues must be in 1..=500");
    let files = paths.iter().cloned().collect::<Vec<_>>();
    let batch = analyzer.batch(&files, Severity::WeakWarning, budget)?;
    let mut unexamined = Vec::new();
    let (mut errors, mut warnings, mut checked) = (0, 0, 0);
    let mut issues = Vec::new();
    for file in &batch.items {
        budget.check()?;
        if file.not_analyzed_reason.is_some() || file.timed_out {
            unexamined.push(file.file_path.clone());
            continue;
        }
        checked += 1;
        for issue in &file.problems {
            if issue.severity == Severity::Error {
                errors += 1;
            } else {
                warnings += 1;
            }
            issues.push((&file.file_path, issue));
        }
    }
    unexamined.extend(files.into_iter().skip(batch.items.len()));
    issues.sort_by_key(|(_, issue)| std::cmp::Reverse(issue.severity));
    let truncated = batch.more || issues.len() > limit;
    let issues=issues.iter().take(limit).map(|(path,issue)|json!({
        "filePath":path,"line":issue.line,"column":issue.column,"severity":issue.severity,
        "inspectionId":issue.inspection_id,"description":issue.description.chars().take(1024).collect::<String>()
    })).collect::<Vec<_>>();
    let status = if errors > 0 {
        "failed"
    } else if paths.is_empty() {
        "noChanges"
    } else if batch.more || !unexamined.is_empty() {
        "incomplete"
    } else {
        "passed"
    };
    Ok(
        json!({"status":status,"checked":checked,"errors":errors,"warnings":warnings,
        "unexamined":unexamined,"issues":issues,"truncated":truncated}),
    )
}

pub fn build_summary(report: &rivo_toolchain::Report, max: usize) -> Value {
    let status = if report.is_success {
        "passed"
    } else {
        "failed"
    };
    let problems = report
        .problems
        .iter()
        .take(max)
        .map(|p| {
            json!({
                "kind":p.kind,"category":crate::failure::category(&p.message),
                "file":p.file,"line":p.line,"column":p.column
            })
        })
        .collect::<Vec<_>>();
    json!({"status":status,"problems":problems,"timedOut":report.timed_out,
        "truncated":report.problems.len()>max})
}
