//! Versioned member-name candidate tables stored outside the project.
use crate::{
    archive, classfile,
    roots::{Kind, Root},
};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use std::{fs, io::Write};
const MAX_TABLE: usize = 32 * 1024 * 1024;

// Preserve the physical entry. Class hierarchy lookup also needs
// the exact binary name of nested classes when sources are attached.
pub(super) fn class_path<'a>(name: &'a str, kind: &Kind) -> Option<&'a str> {
    let path = name.strip_suffix(".class")?;
    Some(if matches!(kind, Kind::Jmod(_)) {
        path.strip_prefix("classes/").unwrap_or(path)
    } else if matches!(kind, Kind::Image) {
        path.split_once('/').map_or(path, |(_, name)| name)
    } else {
        path.strip_prefix("BOOT-INF/classes/").unwrap_or(path)
    })
}

pub(super) fn numbered(path: &str) -> bool {
    path.strip_suffix(".class")
        .unwrap_or(path)
        .rsplit_once('$')
        .is_some_and(|(_, n)| n.starts_with(|c: char| c.is_ascii_digit()))
}

fn build(root: &Root, owner: Option<&dyn Fn(&str) -> bool>, budget: &Budget) -> Result<String> {
    let mut zip = archive::load(root, budget)?;
    let mut table = String::new();
    let mut expanded = 0;
    for i in 0..zip.len() {
        if i % 128 == 0 {
            budget.check()?
        }
        let name = zip.name(i)?;
        let Some(path) = class_path(&name, &root.kind) else {
            continue;
        };
        if path.starts_with("META-INF/")
            || path.ends_with("module-info")
            || path.ends_with("package-info")
            || name.contains(['\t', '\n', '\r'])
        {
            continue;
        }
        if let Some(accepts) = owner
            && (numbered(path) || !accepts(&path.replace(['/', '$'], ".")))
        {
            continue;
        }
        let data = archive::read(&mut zip, &name, budget)?;
        expanded += data.len();
        ensure!(
            expanded <= 512 * 1024 * 1024,
            "Expanded class files exceed limit"
        );
        let mut members = classfile::members(&data)?;
        members.sort_unstable();
        members.dedup();
        table.push_str(&name);
        for m in members {
            if m.contains(['\t', '\n', '\r']) || m.len() > 4096 {
                continue;
            }
            table.push('\t');
            table.push_str(m);
            ensure!(table.len() <= MAX_TABLE, "Member cache exceeds limit");
        }
        table.push('\n');
    }
    Ok(table)
}

pub(super) fn names(
    root: &Root,
    owner: Option<&dyn Fn(&str) -> bool>,
    budget: &Budget,
) -> Result<String> {
    // A filtered table is private to this lookup. It must never occupy
    // the shared archive cache, in memory or on disk.
    if owner.is_some() {
        return build(root, owner, budget);
    }
    let Some(stamp) = root.stamp.cache_key() else {
        return build(root, None, budget);
    };
    let id = blake3::hash(root.path.as_os_str().as_encoded_bytes()).to_hex();
    let key = format!("{stamp}\n");
    let base = Project::cache_base()?.join("library-members-v3");
    let file = base.join(id.as_str());
    if let Ok(meta) = file.symlink_metadata()
        && meta.is_file()
        && meta.len() <= MAX_TABLE as u64
        && let Ok(text) = fs::read_to_string(&file)
        && text.starts_with(&key)
    {
        return Ok(text);
    }
    let table = build(root, None, budget)?;
    if fs::create_dir_all(&base).is_ok()
        && let Ok(mut stage) = tempfile::NamedTempFile::new_in(&base)
        && stage.write_all(key.as_bytes()).is_ok()
        && stage.write_all(table.as_bytes()).is_ok()
    {
        let _ = stage.persist(file);
    }
    Ok(table)
}
