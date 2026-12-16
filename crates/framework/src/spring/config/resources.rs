use super::classpath::Sources;
use super::{Index, placeholders, properties, valid, yaml};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

pub(in crate::spring) struct Setting {
    pub key: String,
    pub value: String,
    pub line: usize,
    pub doc: usize,
}

pub(super) fn resource(path: &Path) -> Option<(bool, Option<&str>)> {
    let properties = match path.extension()?.to_str()? {
        "properties" => true,
        "yml" | "yaml" => false,
        _ => return None,
    };
    let name = path.file_stem()?.to_str()?;
    for base in ["application", "bootstrap"] {
        if name == base {
            return Some((properties, None));
        }
        if let Some(p) = name.strip_prefix(base).and_then(|s| s.strip_prefix('-'))
            && valid(p)
        {
            return Some((properties, Some(p)));
        }
    }
    None
}

fn applies(clause: &str, profile: &str) -> Option<bool> {
    let mut active = false;
    for option in clause.split([',', '|']) {
        let mut all = true;
        for atom in option.split('&').map(str::trim) {
            let name = atom.strip_prefix('!').unwrap_or(atom);
            if !valid(name) {
                return None;
            }
            let present = profile.split(',').any(|p| p.trim() == name);
            all &= if atom.starts_with('!') {
                !present
            } else {
                present
            };
        }
        active |= all;
    }
    Some(active)
}

fn record(
    index: &mut impl Sink,
    path: &str,
    file_profile: Option<&str>,
    source: &'static str,
    profile: Option<&str>,
    settings: Vec<Setting>,
    budget: &Budget,
) -> Result<()> {
    let docs = settings
        .iter()
        .filter(|s| {
            matches!(
                s.key.as_str(),
                "spring.config.activate.on-profile" | "spring.profiles"
            )
        })
        .map(|s| (s.doc, s.value.as_str()))
        .collect::<BTreeMap<_, _>>();
    for s in &settings {
        budget.check()?;
        if !valid(&s.key) {
            continue;
        }
        let doc = docs.get(&s.doc).copied();
        let conditions = [file_profile, doc].into_iter().flatten();
        let active = if source != "SpringBoot" {
            None
        } else if file_profile.is_none() && doc.is_none() {
            Some(true)
        } else if let Some(request) = profile {
            conditions
                .clone()
                .try_fold(true, |ok, expr| applies(expr, request).map(|b| ok && b))
        } else {
            None
        };
        let condition = conditions
            .filter(|v| {
                v.len() <= 512
                    && v.chars()
                        .all(|ch| ch.is_alphanumeric() || "_.-, !&|()".contains(ch))
            })
            .collect::<Vec<_>>()
            .join(" & ");
        index.setting(Declaration {
            path,
            source,
            profile: &condition,
            active,
            setting: s,
        })?;
    }
    Ok(())
}

// Hand each declaration directly to the consumer. The shared reader does
// not retain a project-wide map of configuration values.
pub(in crate::spring) struct Declaration<'a> {
    pub path: &'a str,
    pub source: &'static str,
    pub profile: &'a str,
    pub active: Option<bool>,
    pub setting: &'a Setting,
}

pub(in crate::spring) trait Sink {
    fn setting(&mut self, d: Declaration<'_>) -> Result<()>;
    fn unreadable(&mut self, path: &str);
}

impl Sink for Index {
    fn unreadable(&mut self, path: &str) {
        self.warn(path);
    }
    fn setting(&mut self, d: Declaration<'_>) -> Result<()> {
        let s = d.setting;
        let location = json!({"filePath":d.path,"line":s.line,"key":s.key,"document":s.doc,
            "source":d.source,"profile":(!d.profile.is_empty()).then_some(d.profile),"active":d.active});
        self.add(&s.key, location, true)?;
        for (key, default) in placeholders(&s.value) {
            self.add(key,json!({"filePath":d.path,"line":s.line,"kind":"Placeholder","sourceKey":s.key,"hasDefault":default}),false)?;
        }
        Ok(())
    }
}

pub(in crate::spring) fn collect(
    p: &Project,
    db: &Snapshot,
    index: &mut impl Sink,
    profile: Option<&str>,
    budget: &Budget,
) -> Result<()> {
    let mut bytes = 0;
    let mut files = 0;
    let mut sources = Sources::discover(p, db, budget)?;
    while let Some(file) = sources.next() {
        budget.check()?;
        let props = file.properties;
        let file_profile = file.profile.as_deref();
        files += 1;
        ensure!(files <= 1024, "Too many Spring configuration files");
        let path = file.path;
        let Ok(data) = p.bytes(&path, 2 * 1024 * 1024) else {
            index.unreadable(&path);
            continue;
        };
        bytes += data.len();
        ensure!(
            bytes <= 16 * 1024 * 1024,
            "Spring configuration size exceeded"
        );
        let text = match String::from_utf8(data) {
            Ok(valid) => valid,
            Err(e) if props => e.into_bytes().into_iter().map(char::from).collect(),
            Err(_) => {
                index.unreadable(&path);
                continue;
            }
        };
        let text = text.trim_start_matches('\u{feff}');
        let parsed = if props {
            properties::parse(text, budget)
        } else {
            yaml::parse(text, budget)
        };
        match parsed {
            Ok(items) => {
                sources.enqueue(&items);
                record(
                    index,
                    &path,
                    file_profile,
                    file.source,
                    profile,
                    items,
                    budget,
                )?;
            }
            Err(_) => {
                budget.check()?;
                index.unreadable(&path);
            }
        }
    }
    Ok(())
}
