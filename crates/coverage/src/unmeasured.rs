//! Exact coverage keeps the executable lines of compiled Java files which
//! selectors excluded from instrumentation. Never add them to class totals.
use crate::{model::Report, store::Metadata};
use anyhow::{Result, ensure};
use rivo_core::{Budget, MAX_FILE_BYTES, Project, slash};
use std::{collections::BTreeSet, path::Path};

pub(super) fn collect(
    project: &Project,
    meta: &Metadata,
    report: &mut Report,
    budget: &Budget,
) -> Result<()> {
    if meta.excluded.is_empty() {
        return Ok(());
    }
    // Restrict traversal to packages that contain excluded project classes.
    // Nested classes share the top-level source file.
    let mut packages = BTreeSet::new();
    for name in meta.excluded.keys() {
        let name = name.replace('.', "/");
        for ancestor in Path::new(&name).ancestors().skip(1) {
            if !packages.insert(ancestor.to_owned()) {
                break;
            }
        }
    }
    let mut remaining = 512 * 1024 * 1024usize;
    let mut total = 0;
    let mut visited = BTreeSet::new();
    for dir in super::output_dirs(project, meta.tests, budget)? {
        let classes = Project::open(&dir)?;
        ensure!(
            classes.root() == dir,
            "Class directory changed while loading coverage"
        );
        let mut pending = vec![".".into()];
        while let Some(parent) = pending.pop() {
            budget.check()?;
            pending.extend(
                classes
                    .direct_dirs(&parent, budget)?
                    .into_iter()
                    .filter(|dir| packages.contains(dir)),
            );
            for file in classes.direct_files(parent, budget)? {
                let Some(name) = slash(&file).strip_suffix(".class").map(str::to_owned) else {
                    continue;
                };
                let class = name.replace('/', ".");
                let top = class.split('$').next().unwrap_or(&class);
                let Some(path) = meta.excluded.get(&class).or_else(|| meta.excluded.get(top))
                else {
                    continue;
                };
                if report.files.contains_key(path) || !visited.insert(file.clone()) {
                    continue;
                }
                let bytes = classes.bytes(&file, MAX_FILE_BYTES)?;
                ensure!(
                    bytes.len() <= remaining,
                    "Unmeasured class files exceed 512 MiB"
                );
                remaining -= bytes.len();
                let lines = rivo_classpath::executable_lines(&bytes, &name)?;
                total += lines.len();
                ensure!(total <= 2_000_000, "Unmeasured classes exceed line limit");
                report
                    .unmeasured
                    .entry(path.clone())
                    .or_default()
                    .extend(lines);
            }
        }
    }
    Ok(())
}
