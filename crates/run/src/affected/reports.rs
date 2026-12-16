//! Read only per-test evidence. JUnit properties, output streams and failure
//! messages can contain credentials and are intentionally never returned.
use super::{Group, Summary};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use roxmltree::{Document, ParsingOptions};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(PartialEq, Eq)]
pub(super) struct Stamp {
    time: SystemTime,
    len: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    change: (i64, i64),
}
pub(super) fn files(
    project: &Project,
    path: &Path,
    budget: &Budget,
) -> Result<BTreeMap<PathBuf, Stamp>> {
    let mut out = BTreeMap::new();
    for path in project.direct_files(path, budget)? {
        budget.check()?;
        if !path.file_name().is_some_and(|s| {
            let name = s.to_string_lossy();
            name.starts_with("TEST-") && name.ends_with(".xml")
        }) {
            continue;
        }
        ensure!(out.len() < 4096, "Too many test reports");
        let info = project.open_regular(&path, u64::MAX)?.metadata()?;
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        out.insert(
            path,
            Stamp {
                time: info.modified()?,
                len: info.len(),
                #[cfg(unix)]
                inode: info.ino(),
                #[cfg(unix)]
                change: (info.ctime(), info.ctime_nsec()),
            },
        );
    }
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Case {
    selector: String,
    status: &'static str,
    file_path: String,
    line: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure_line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
}

fn location(trace: &str, class: &str, method: &str) -> Option<u32> {
    let frame = format!("{class}.{method}(");
    trace.lines().find_map(|s| {
        let raw = s
            .trim()
            .strip_prefix("at ")?
            .strip_prefix(&frame)?
            .strip_suffix(')')?;
        raw.rsplit_once(':')?.1.parse().ok()
    })
}

pub(super) fn collect(
    bytes: &[u8],
    group: &Group<'_>,
    out: &mut Summary,
    missing: &mut BTreeSet<String>,
    budget: &Budget,
) -> Result<()> {
    let doc = Document::parse_with_options(
        std::str::from_utf8(bytes)?,
        ParsingOptions {
            nodes_limit: 200_000,
            ..Default::default()
        },
    )?;
    for item in doc.descendants().filter(|n| n.has_tag_name("testcase")) {
        budget.check()?;
        ensure!(
            out.cases.len() + out.unexpected < 4096,
            "Too many reported tests"
        );
        let class = item.attribute("classname").unwrap_or_default();
        let name = item.attribute("name").unwrap_or_default();
        let method = name.split(['(', '[']).next().unwrap_or_default().trim_end();
        let selector = format!("{class}#{method}");
        let Some(source) = group.methods.get(&selector) else {
            out.unexpected += 1;
            continue;
        };
        missing.remove(&selector);
        let mut case = Case {
            selector,
            status: "passed",
            file_path: source.file_path.clone(),
            line: source.line,
            failure_type: None,
            failure_line: None,
            duration_ms: item
                .attribute("time")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|t| t.is_finite() && *t >= 0.0)
                .map(|t| (t * 1000.0).round() as u64),
        };
        if let Some(fail) = item
            .children()
            .find(|node| node.has_tag_name("failure") || node.has_tag_name("error"))
        {
            out.failed += 1;
            case.status = "failed";
            case.failure_type = fail
                .attribute("type")
                .filter(|s| {
                    s.len() <= 512 && s.chars().all(|c| c.is_alphanumeric() || "._$".contains(c))
                })
                .map(str::to_owned);
            case.failure_line = location(fail.text().unwrap_or_default(), class, method);
        } else if item.children().any(|n| n.has_tag_name("skipped")) {
            out.skipped += 1;
            case.status = "skipped";
        } else {
            out.passed += 1;
        }
        out.cases.push(case);
    }
    Ok(())
}
