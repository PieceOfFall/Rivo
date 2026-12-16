use crate::{callers, emit};
use anyhow::{Result, bail, ensure};
use rivo_core::{Budget, Change, Project, slash};
use rivo_java::Snapshot;
use rivo_syntax::Lang;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Default)]
pub(super) struct Batch {
    pub changes: Vec<Change>,
    converted: Vec<Value>,
    errors: Vec<Value>,
    external: BTreeSet<String>,
}
impl Batch {
    pub fn report(self) -> Value {
        let mut out = json!({"converted":self.converted,"errors":self.errors});
        if !self.external.is_empty() {
            out["externalUsageFiles"] =
                json!(self.external.into_iter().take(50).collect::<Vec<_>>());
        }
        out
    }
}

fn destination(project: &Project, path: &str, reserved: &mut BTreeSet<String>) -> Result<String> {
    let src = Path::new(path);
    let stem = src.file_stem().and_then(|n| n.to_str()).unwrap_or("Source");
    for n in 0..=1000 {
        let candidate = if n == 0 {
            src.with_extension("kt")
        } else {
            src.with_file_name(format!("{stem}{n}.kt"))
        };
        if project.snapshot(&candidate)?.is_none() && reserved.insert(slash(&candidate)) {
            return Ok(slash(&candidate));
        }
    }
    bail!("No available Kotlin file name for {path}")
}

pub(super) fn plan(
    project: &Project,
    db: &Snapshot,
    paths: Vec<String>,
    fix: bool,
    budget: &Budget,
) -> Result<Batch> {
    let mut batch = Batch::default();
    let mut ready = Vec::new();
    let mut names = BTreeSet::new();
    let mut bytes = 0usize;
    let mut bindings = BTreeMap::new();
    let ids = paths
        .iter()
        .map(|path| db.file(path))
        .collect::<Result<Vec<_>>>()?;
    let layouts = crate::hierarchy::analyze(db, &ids, budget)?;
    for (path, id) in paths.into_iter().zip(ids) {
        budget.check()?;
        let src = db.files[id as usize].checked_text(project)?;
        bytes += src.len();
        ensure!(bytes <= 16 * 1024 * 1024, "Java selection exceeds 16 MiB");
        match emit::convert(&src, fix, &layouts[&id], &BTreeSet::new(), budget) {
            Ok(output) => {
                let target = destination(project, &path, &mut names)?;
                bindings.insert(id, output.properties);
                ready.push((id, path, src, target, output.text));
            }
            Err(e) => {
                budget.check()?;
                batch
                    .errors
                    .push(json!({"javaPath":path,"message":e.to_string()}));
            }
        }
    }
    let mut patched = callers::rewrite(project, db, &bindings, fix, budget)?;
    let mut removals = Vec::new();
    for (id, path, before, target, mut code) in ready {
        budget.check()?;
        if let Some(patch) = patched.remove(&id) {
            code = emit::convert(
                &patch.edited,
                fix,
                &layouts[&id],
                &patch.setter_ends,
                budget,
            )?
            .text;
        }
        let syntax = rivo_syntax::parse(Lang::Kotlin, &code, budget)?;
        ensure!(
            syntax.diagnostics.is_empty(),
            "Kotlin syntax validation failed for {target}. No changes applied."
        );
        batch.changes.push(Change::new(&target, None, Some(&code)));
        removals.push(Change::new(&path, Some(&before), None));
        batch
            .converted
            .push(json!({"javaPath":path,"kotlinPath":target}));
    }
    for (id, patch) in patched {
        let path = db.path(id);
        batch.external.insert(path.into());
        batch
            .changes
            .push(Change::new(path, Some(&patch.source), Some(&patch.edited)));
    }
    // All new destinations must exist before removing the original sources.
    batch.changes.extend(removals);
    Ok(batch)
}
