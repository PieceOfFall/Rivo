//! Normalized executable lines. Both readers feed this representation so
//! grouping, source selection and package aggregation have identical rules.
use anyhow::{Result, ensure};
use rivo_core::{Project, slash};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Selectors {
    pub file_paths: BTreeSet<String>,
    pub package_names: BTreeSet<String>,
    pub class_names: BTreeSet<String>,
}

fn in_package(class: &str, package: &str) -> bool {
    package.is_empty()
        || class
            .strip_prefix(package)
            .is_some_and(|s| s.starts_with('.'))
}

impl Selectors {
    pub(crate) fn includes(&self, class: &str) -> bool {
        (self.class_names.is_empty() && self.package_names.is_empty())
            || self.class_names.contains(class)
            || self.package_names.iter().any(|p| in_package(class, p))
    }
    pub(crate) fn check(&self) -> Result<()> {
        ensure!(
            self.class_names.len() + self.package_names.len() + self.file_paths.len() <= 1024,
            "Too many coverage selectors"
        );
        Ok(())
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Stats {
    pub total_classes: u64,
    pub covered_classes: u64,
    pub total_methods: u64,
    pub covered_methods: u64,
    pub total_lines: u64,
    pub covered_lines: u64,
    pub total_branches: u64,
    pub covered_branches: u64,
}

impl Stats {
    fn add(&mut self, rhs: &Self) {
        self.total_classes += rhs.total_classes;
        self.covered_classes += rhs.covered_classes;
        self.total_methods += rhs.total_methods;
        self.covered_methods += rhs.covered_methods;
        self.total_lines += rhs.total_lines;
        self.covered_lines += rhs.covered_lines;
        self.total_branches += rhs.total_branches;
        self.covered_branches += rhs.covered_branches;
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Class {
    pub name: String,
    pub path: String,
    pub stats: Stats,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Line {
    pub hits: u32,
    pub branches: u64,
    pub covered: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missed_instructions: bool,
}
impl Line {
    pub fn branch(&mut self, hits: u32) {
        self.branches += 1;
        self.covered += u64::from(hits > 0);
    }
    pub fn merge(&mut self, other: Line) {
        self.hits = self.hits.saturating_add(other.hits);
        self.branches += other.branches;
        self.covered += other.covered;
        self.missed_instructions |= other.missed_instructions;
    }
    fn status(&self) -> &'static str {
        if self.hits == 0 {
            "none"
        } else if self.covered < self.branches || self.missed_instructions {
            "partial"
        } else {
            "full"
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Report {
    pub exact: bool,
    pub classes: Vec<Class>,
    pub files: BTreeMap<String, BTreeMap<u32, Line>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unmeasured: BTreeMap<String, BTreeSet<u16>>,
}

fn source(p: &Project, file: &str) -> Result<String> {
    if let Ok(path) = p.resolve_uri(file)
        && p.open_regular(&path, rivo_core::MAX_FILE_BYTES).is_ok()
    {
        return Ok(slash(&path));
    }
    anyhow::bail!("Source file '{file}' was not found in the project.")
}

impl Report {
    pub fn new(exact: bool) -> Self {
        Self {
            exact,
            classes: Vec::new(),
            files: BTreeMap::new(),
            unmeasured: BTreeMap::new(),
        }
    }

    pub fn file(&self, project: &Project, run_id: &str, file: &str) -> Result<Value> {
        let path = source(project, file)?;
        ensure!(
            path.ends_with(".java") || path.ends_with(".kt") || path.ends_with(".kts"),
            "Expected a Java or Kotlin source file for coverage: {file}"
        );
        let mut data = json!({"runId":run_id,"filePath":path,"full":[],"partial":[],"none":[]});
        if self.exact {
            data["hits"] = json!({});
        }
        let fallback;
        let lines = if let Some(lines) = self.files.get(&path) {
            lines
        } else if let Some(numbers) = self.unmeasured.get(&path) {
            fallback = numbers
                .iter()
                .map(|&n| (u32::from(n), Line::default()))
                .collect();
            &fallback
        } else {
            return Ok(data);
        };
        let mut iter = lines.iter().peekable();
        while let Some((&start, line)) = iter.next() {
            let mut end = start;
            let state = line.status();
            while let Some(&(&n, next)) = iter.peek() {
                if end.checked_add(1) != Some(n)
                    || state != next.status()
                    || (self.exact && next.hits != line.hits)
                {
                    break;
                }
                end = n;
                iter.next();
            }
            let label = if start == end {
                start.to_string()
            } else {
                format!("{start}-{end}")
            };
            data[state]
                .as_array_mut()
                .expect("line state")
                .push(json!(label));
            if self.exact && line.hits != 0 {
                data["hits"][label] = json!(line.hits);
            }
        }
        Ok(data)
    }

    pub fn stats(&self, p: &Project, run_id: &str, filters: &Selectors) -> Result<Value> {
        filters.check()?;
        let mut results = Vec::new();
        for (kind, names) in [
            ("file", &filters.file_paths),
            ("package", &filters.package_names),
            ("class", &filters.class_names),
        ] {
            for name in names {
                let mut result = json!({"type":kind,"name":name});
                let selector = if kind == "file" {
                    match source(p, name) {
                        Ok(path) => path,
                        Err(err) => {
                            result["error"] = json!(err.to_string());
                            results.push(result);
                            continue;
                        }
                    }
                } else {
                    name.clone()
                };
                let mut stats = Stats::default();
                for class in &self.classes {
                    let selected = match kind {
                        "file" => class.path == selector,
                        "package" => in_package(&class.name, &selector),
                        _ => {
                            class.name == selector
                                || class
                                    .name
                                    .strip_prefix(&selector)
                                    .is_some_and(|s| s.starts_with('$'))
                        }
                    };
                    if selected {
                        stats.add(&class.stats)
                    }
                }
                if stats.total_classes == 0 {
                    result["error"] = json!(format!(
                        "Coverage statistics for {kind} '{name}' were not found in this run."
                    ));
                } else {
                    result["stats"] = json!(stats);
                }
                results.push(result);
            }
        }
        if results.is_empty() {
            let mut stats = Stats::default();
            for class in &self.classes {
                stats.add(&class.stats);
            }
            if stats.total_classes == 0 {
                results.push(json!({"type":"all","error":"Coverage statistics were not produced for this run."}));
            } else {
                results.push(json!({"type":"all","stats":stats}));
            }
        }
        Ok(json!({"runId":run_id,"results":results}))
    }
}
