use crate::{Configuration, Target};
use anyhow::{Context, Result};
use rivo_core::{Budget, Project};
use rivo_java::{Snapshot, SymbolId};
use rivo_syntax::{Kind, Lang, Symbol};
use rivo_toolchain::jdk;
use serde::Serialize;
use std::{collections::BTreeMap, path::Path};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunPoint {
    pub line: u32,
    pub description: String,
    pub element_text: String,
    #[serde(skip)]
    pub configuration: Configuration,
}

pub fn is_test(s: &Symbol) -> bool {
    s.kind == Kind::Method
        && [
            "Test",
            "TestFactory",
            "TestTemplate",
            "RepeatedTest",
            "ParameterizedTest",
            "Testable",
            "Theory",
        ]
        .iter()
        .any(|name| s.annotated(name).is_some())
}
pub use rivo_syntax::is_main;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointStyle {
    Idea,
    Native,
}

pub fn run_points(
    project: &Project,
    db: &Snapshot,
    path: &str,
    style: PointStyle,
    budget: &Budget,
) -> Result<Vec<RunPoint>> {
    project.require_file(path)?;
    if Lang::for_path(path).is_none() {
        return Ok(Vec::new());
    }
    let file = db.file(path)?;
    let (model, _) = rivo_toolchain::gradle::workspace(project, budget)?;
    let module = model.module_for(Path::new(path));
    let level = module
        .and_then(|m| m.java_version_for(Path::new(path)))
        .and_then(jdk::version)
        .or_else(|| jdk::java_home().and_then(|home| jdk::major(&home)));
    let unit = db.unit(file);
    let mut points = BTreeMap::new();
    let mut java_label = None;
    for (local, s) in unit.symbols.iter().enumerate() {
        let test = is_test(s);
        if !test && !is_main(s, unit.lang, level) {
            continue;
        }
        let id = SymbolId {
            file,
            local: local as u32,
        };
        let owner = db.owner_type(id);
        let class = if let Some(class) = owner {
            db.binary_name(class)
        } else {
            let stem = Path::new(path)
                .file_stem()
                .and_then(|n| n.to_str())
                .context("Missing source filename")?;
            let suffix = if unit.lang == Lang::Kotlin { "Kt" } else { "" };
            let prefix = if unit.package.is_empty() {
                String::new()
            } else {
                format!("{}.", unit.package)
            };
            format!("{prefix}{stem}{suffix}")
        };
        let target = if test {
            Target::Test {
                class: class.clone(),
                method: Some(s.name.clone()),
            }
        } else {
            Target::Main(class.clone())
        };
        let kind = if test { "JUnit" } else { "Application" };
        let name = format!("{class}.{}", s.name);
        let mut run = Configuration::temporary(name.clone(), kind, target);
        run.module = module.map(|m| m.name.clone());
        if !test
            && style == PointStyle::Idea
            && unit.lang == Lang::Java
            && let Some(owner) = owner
        {
            let ty = db.symbol(owner);
            let fq = db.fqn(owner);
            if java_label.is_none() {
                let named = crate::configurations(project, budget)?
                    .into_iter()
                    .find(|cfg| matches!(&cfg.target,Target::Main(name) if name == &class));
                java_label = Some(
                    named
                        .map(|cfg| cfg.name)
                        .unwrap_or_else(|| format!("{}.main()", ty.name)),
                );
            }
            let display = java_label.as_deref().unwrap();
            let description = format!(
                "Run '{display}'\nDebug '{display}'\nRun '{display}' with Coverage\nRun with Profiler"
            );
            let params = s
                .params
                .iter()
                .map(|param| {
                    format!(
                        "{} {}",
                        param.ty.trim_start_matches("java.lang."),
                        param.name
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            points.entry(ty.at.line).or_insert(RunPoint {
                line: ty.at.line,
                description: description.clone(),
                element_text: fq.clone(),
                configuration: run.clone(),
            });
            points.entry(s.at.line).or_insert(RunPoint {
                line: s.at.line,
                description,
                element_text: format!("{}({params}): {} of class {fq}", s.name, s.ty),
                configuration: run,
            });
            continue;
        }
        points.entry(s.at.line).or_insert(RunPoint {
            line: s.at.line,
            description: format!("Run '{name}()'"),
            element_text: format!("{}()", s.name),
            configuration: run,
        });
        if test && let Some(owner) = owner {
            let ty = db.symbol(owner);
            let mut spec = Configuration::temporary(
                class.clone(),
                kind,
                Target::Test {
                    class: class.clone(),
                    method: None,
                },
            );
            spec.module = module.map(|m| m.name.clone());
            points.entry(ty.at.line).or_insert(RunPoint {
                line: ty.at.line,
                description: format!("Run '{class}'"),
                element_text: ty.name.clone(),
                configuration: spec,
            });
        }
    }
    Ok(points.into_values().collect())
}
