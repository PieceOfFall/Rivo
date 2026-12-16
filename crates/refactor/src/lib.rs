//! Build a complete, type-checked edit plan before the first write.
//! Planning, preview and applying share the same implementation.
mod collect;
mod conflict;
mod edits;
pub mod extract;
mod family;
mod generated;
mod launchers;
mod mapper;
mod mapstruct;
mod review;
mod selection;
pub mod signature;
mod target;
pub mod variable;

use anyhow::{Result, ensure};
use rivo_core::{Budget, Change, Project, slash};
use rivo_java::{Definition, Resolver, Snapshot};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fmt};

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Rename {
    pub path_in_project: String,
    pub symbol_name: String,
    pub new_name: String,
    pub context_snippet: Option<String>,
    pub line: Option<i64>,
    pub column: Option<i64>,
    pub target_index: Option<i64>,
    pub preview: Option<bool>,
    pub apply_automatic_renamers: Option<bool>,
}

pub struct Plan {
    pub result: Value,
    pub changes: Vec<Change>,
    moved: BTreeMap<String, String>,
}

impl Plan {
    pub fn apply(mut self, p: &Project, budget: &Budget) -> Result<Value> {
        if self.result["ok"] != true {
            return Ok(self.result);
        }
        if let Err(e) = p.commit(&self.changes, budget) {
            let mut stop = Stop::new("write_failed", format!("{e:#}"));
            stop.0["resolvedSymbol"] = self.result["resolvedSymbol"].take();
            return Ok(stop.0);
        }
        self.result["applied"] = true.into();
        let moved: Vec<_> = self
            .moved
            .into_iter()
            .map(|(previous, path)| json!({"previousPath":previous,"path":path}))
            .collect();
        if self.result.get("operations").is_some() {
            self.result["renamedFiles"] = moved.into();
        } else if let Some(file) = moved.first() {
            self.result["renamedFile"] = file.clone();
        }
        Ok(self.result)
    }
    pub fn diff(&self, budget: &Budget) -> Result<String> {
        let mut out = String::new();
        for change in &self.changes {
            budget.check()?;
            let path = slash(&change.path);
            if path.starts_with(".run/") || path.starts_with(".idea/") {
                // XML options may share a line with tokens, arguments or passwords.
                out.push_str(&format!("--- a/{path}\n+++ b/{path}\n[Run configuration target changed. Private settings omitted.]\n"));
                ensure!(out.len() <= 2 * 1024 * 1024, "Preview exceeds 2 MiB");
                continue;
            }
            let old_name = if change.before.is_none() {
                "/dev/null".into()
            } else {
                format!("a/{path}")
            };
            let new_name = if change.after.is_none() {
                "/dev/null".into()
            } else {
                format!("b/{path}")
            };
            let old = change.before.as_deref().unwrap_or("");
            let new = change.after.as_deref().unwrap_or("");
            ensure!(
                old.len() + new.len() < 4 * 1024 * 1024,
                "File too large to preview safely"
            );
            let diff = similar::TextDiff::configure()
                .timeout(
                    budget
                        .remaining()
                        .min(std::time::Duration::from_millis(200)),
                )
                .diff_lines(old, new);
            out.push_str(&diff.unified_diff().header(&old_name, &new_name).to_string());
            ensure!(out.len() <= 2 * 1024 * 1024, "Preview exceeds 2 MiB");
        }
        Ok(out)
    }
}

#[derive(Debug)]
struct Stop(Value);
impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0["error"]["hint"])
    }
}
impl std::error::Error for Stop {}
impl Stop {
    fn at(self, path: &str, span: rivo_syntax::Span) -> Self {
        self.with(
            "location",
            serde_json::json!({"filePath":path,"line":span.line,"column":span.column}),
        )
    }
    fn new(kind: &str, hint: impl Into<String>) -> Self {
        Self(json!({"ok":false,"applied":false,"error":{"kind":kind,"hint":hint.into()}}))
    }
    fn with(mut self, key: &str, value: Value) -> Self {
        self.0[key] = value;
        self
    }
    fn conflict(path: &str, description: impl Into<String>) -> Self {
        Self::new(
            "conflicts_found",
            "A conflict refused the rename and nothing changed. Choose another newName.",
        )
        .with(
            "conflicts",
            json!([{"description":description.into(),"filePath":path}]),
        )
    }
}
struct Session<'a> {
    project: &'a Project,
    resolver: Resolver<'a>,
    budget: &'a Budget,
    resolved: Option<Value>,
    idea: bool,
    dispatch_uses: usize,
    mappings: Option<rivo_framework::mapstruct::Mappings>,
    edits: BTreeMap<String, edits::FileEdits>,
    move_to: BTreeMap<String, String>,
    destinations: BTreeMap<String, Definition>,
}

pub fn plan(project: &Project, db: &Snapshot, req: &Rename, budget: &Budget) -> Result<Plan> {
    batch(project, db, std::slice::from_ref(req), budget)
}

pub fn plan_idea(project: &Project, db: &Snapshot, req: &Rename, budget: &Budget) -> Result<Plan> {
    prepare_batch(project, db, std::slice::from_ref(req), budget, true)
}

pub fn batch(
    project: &Project,
    db: &Snapshot,
    requests: &[Rename],
    budget: &Budget,
) -> Result<Plan> {
    prepare_batch(project, db, requests, budget, false)
}

fn prepare_batch(
    project: &Project,
    db: &Snapshot,
    requests: &[Rename],
    budget: &Budget,
    idea: bool,
) -> Result<Plan> {
    ensure!((1..=64).contains(&requests.len()), "Supply 1 to 64 renames");
    let mut session = Session {
        project,
        resolver: Resolver::new(db),
        budget,
        resolved: None,
        idea,
        dispatch_uses: 0,
        mappings: None,
        edits: BTreeMap::new(),
        move_to: BTreeMap::new(),
        destinations: BTreeMap::new(),
    };
    let mut operations = vec![];
    let proposed = (|| -> Result<Plan> {
        for req in requests {
            session.resolved = None;
            session.prepare(req)?;
            operations.push(json!({"resolvedSymbol":session.resolved,"newName":req.new_name}));
        }
        let mut plan = session.finish()?;
        if requests.len() > 1 {
            plan.result
                .as_object_mut()
                .unwrap()
                .remove("resolvedSymbol");
            plan.result["operations"] = operations.into();
        }
        Ok(plan)
    })();
    match proposed {
        Ok(plan) => Ok(plan),
        Err(e) => {
            let mut refused = e.downcast::<Stop>()?.0;
            if let Some(resolved) = session.resolved {
                refused["resolvedSymbol"] = resolved;
            }
            Ok(Plan {
                result: refused,
                changes: vec![],
                moved: BTreeMap::new(),
            })
        }
    }
}
impl Session<'_> {
    fn prepare(&mut self, q: &Rename) -> Result<()> {
        self.budget.check()?;
        ensure!(
            !q.path_in_project.trim().is_empty(),
            "pathInProject is required"
        );
        let path = slash(&self.project.resolve_uri(&q.path_in_project)?);
        let db = self.resolver.db;
        let file = db.file(&path)?;
        let chosen = self.select(file, q)?;
        let (def, targets) = self.family(chosen, q)?;
        let new = &q.new_name;
        self.resolved = Some(db.symbol_info(self.project, def, 0)?["symbolInfo"].clone());
        if new == db.definition_name(def) {
            return Err(Stop::new(
                "new_name_matches_current",
                format!("The symbol already has the name '{new}'."),
            )
            .into());
        }
        let lang = db.unit(def.symbol.file).lang;
        if !target::valid(new, lang) {
            return Err(Stop::new(
                "new_name_invalid",
                format!("'{new}' is not a valid identifier for {lang:?}."),
            )
            .into());
        }
        for &target in &targets {
            self.check_collision(target, new)?;
            self.collect(target, new)?;
        }
        if q.apply_automatic_renamers.unwrap_or(true) {
            self.related_names(def, new)?;
        }
        self.launcher_links(&targets, new)?;
        self.mapstruct_links(&targets, new)?;
        self.mapper_links(&targets, new)
    }
}
