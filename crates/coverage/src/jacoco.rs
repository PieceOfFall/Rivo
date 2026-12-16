//! JaCoCo's XML report contains instruction coverage and branch counts,
//! but never the number of times a line executed.
use crate::model::{Class, Line, Report, Stats};
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::BTreeMap;

fn count(node: Node<'_, '_>, name: &str) -> Result<u32> {
    Ok(node
        .attribute(name)
        .context("Missing JaCoCo counter")?
        .parse()?)
}

fn class_stats(node: Node<'_, '_>) -> Result<Stats> {
    let mut stats = Stats::default();
    for c in node.children().filter(|c| c.has_tag_name("counter")) {
        let covered = u64::from(count(c, "covered")?);
        let total = covered + u64::from(count(c, "missed")?);
        match c.attribute("type").unwrap_or_default() {
            "CLASS" => (stats.total_classes, stats.covered_classes) = (total, covered),
            "METHOD" => (stats.total_methods, stats.covered_methods) = (total, covered),
            "LINE" => (stats.total_lines, stats.covered_lines) = (total, covered),
            "BRANCH" => (stats.total_branches, stats.covered_branches) = (total, covered),
            _ => {}
        }
    }
    Ok(stats)
}

pub(super) fn decode(
    xml: &str,
    paths: &BTreeMap<String, String>,
    budget: &Budget,
) -> Result<Report> {
    // JaCoCo emits a DOCTYPE referencing report.dtd. No external entity loader.
    let doc = Document::parse_with_options(
        xml,
        ParsingOptions {
            allow_dtd: true,
            nodes_limit: 3_000_000,
            ..Default::default()
        },
    )?;
    let mut report = Report::new(false);
    for package in doc.descendants().filter(|n| n.has_tag_name("package")) {
        budget.check()?;
        let mut source_paths = BTreeMap::new();
        for class in package.children().filter(|n| n.has_tag_name("class")) {
            let name = class
                .attribute("name")
                .context("Missing class name")?
                .replace('/', ".");
            let top = name.split('$').next().unwrap_or(&name);
            let Some(path) = paths.get(top) else { continue };
            if let Some(file) = class.attribute("sourcefilename") {
                source_paths.insert(file, path);
            }
            let stats = class_stats(class)?;
            if stats.total_classes > 0 {
                report.classes.push(Class {
                    name,
                    path: path.clone(),
                    stats,
                });
            }
        }
        for file in package.children().filter(|n| n.has_tag_name("sourcefile")) {
            let Some(&path) = file.attribute("name").and_then(|s| source_paths.get(s)) else {
                continue;
            };
            let lines = report.files.entry(path.clone()).or_default();
            for n in file.children().filter(|n| n.has_tag_name("line")) {
                let number = count(n, "nr")?;
                ensure!(number > 0, "Invalid JaCoCo source line");
                let covered = u64::from(count(n, "cb")?);
                let branches = covered + u64::from(count(n, "mb")?);
                let hits = u32::from(count(n, "ci")? > 0);
                lines.insert(
                    number,
                    Line {
                        hits,
                        branches,
                        covered,
                        missed_instructions: count(n, "mi")? > 0,
                    },
                );
            }
        }
    }
    Ok(report)
}
