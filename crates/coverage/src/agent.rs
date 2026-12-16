//! Translate project source selectors to agent filters. Only project classes
//! present in the source map will be counted, including unloaded classes.
use crate::store::Metadata;
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::Snapshot;
use rivo_toolchain::artifacts;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    path::Path,
};

pub(super) fn source_map(db: &Snapshot, budget: &Budget) -> Result<BTreeMap<String, String>> {
    let mut paths = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    for file in &db.files {
        budget.check()?;
        let unit = &file.unit;
        let mut insert = |class: String| {
            if paths
                .insert(class.clone(), file.path.clone())
                .is_some_and(|path| path != file.path)
            {
                ambiguous.insert(class);
            }
        };
        for (n, s) in unit.symbols.iter().enumerate() {
            if s.kind.is_type() && s.owner.is_none() {
                insert(unit.fqn(n));
            }
        }
        if let Some(stem) = Path::new(&file.path).file_stem().and_then(|s| s.to_str()) {
            let prefix = if unit.package.is_empty() {
                String::new()
            } else {
                format!("{}.", unit.package)
            };
            if file.path.ends_with(".kt") {
                insert(format!("{prefix}{stem}Kt"));
            } else if !unit.symbols.iter().any(|s| s.kind.is_type()) {
                insert(format!("{prefix}{stem}"));
            }
        }
    }
    for name in ambiguous {
        paths.remove(&name);
    }
    Ok(paths)
}

pub(super) fn options(dir: &Path, meta: &Metadata) -> Result<Vec<OsString>> {
    // Collapse package prefixes on large projects. Post-filter both report
    // formats using the full class map, not just the launch-time pattern.
    let mut prefixes = BTreeSet::new();
    for name in meta.paths.keys() {
        let package = name
            .split_once('.')
            .map(|(first, _)| format!("{first}."))
            .unwrap_or_else(|| name.clone());
        if package
            .chars()
            .all(|c| c == '.' || c == '_' || c == '$' || c.is_alphanumeric())
        {
            prefixes.insert(package);
        }
    }
    if prefixes.is_empty() {
        // A valid filter may select none of the source types in this build.
        prefixes.insert("rivo.no.such.project.package.".into());
    }
    let path = dir
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("Non-UTF-8 coverage path"))?;
    ensure!(
        !path.contains(['\n', '\r', ',']),
        "Invalid coverage cache path"
    );
    if meta.exact {
        let jar = artifacts::required("coverage")?;
        let patterns = prefixes
            .iter()
            .map(|p| format!("{}.*", regex::escape(p)))
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(
            dir.join("agent.args"),
            format!("{path}/session.ic\nfalse\ntrue\ntrue\nfalse\n{patterns}\n"),
        )?;
        Ok(vec![
            "-Didea.coverage.calculate.hits=true".into(),
            format!("-javaagent:{}={path}/agent.args", jar.display()).into(),
        ])
    } else {
        let jar = artifacts::required("jacoco-agent")?;
        artifacts::required("jacoco-cli")?;
        let includes = prefixes
            .iter()
            .map(|p| format!("{p}*"))
            .collect::<Vec<_>>()
            .join(":");
        ensure!(
            includes.len() <= 65536,
            "Too many root packages to instrument"
        );
        Ok(vec![
            format!(
                "-javaagent:{}=destfile={path}/session.exec,append=true,includes={includes}",
                jar.display()
            )
            .into(),
        ])
    }
}
