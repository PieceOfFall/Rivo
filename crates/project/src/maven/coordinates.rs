//! Fixed Maven coordinates. POMs never get to choose filesystem paths.
//! All dependency lookups are relative to a configured repository capability.
use super::{ContextData, child, value};
use roxmltree::Node;
use std::{collections::BTreeSet, path::PathBuf};

pub(super) fn segment(s: &str) -> bool {
    s.len() <= 200
        && s.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
        })
}

pub(super) fn file(
    name: &str,
    version: &str,
    classifier: Option<&str>,
    suffix: &str,
) -> Option<PathBuf> {
    let (group, artifact) = name.split_once(':')?;
    if ![group, artifact, version].into_iter().all(segment) || !classifier.is_none_or(segment) {
        return None;
    }
    let classifier = classifier.map(|c| format!("-{c}")).unwrap_or_default();
    Some(
        PathBuf::from(group.replace('.', "/"))
            .join(artifact)
            .join(version)
            .join(format!("{artifact}-{version}{classifier}.{suffix}")),
    )
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Key {
    pub name: String,
    pub kind: String,
    pub classifier: Option<String>,
}
impl Key {
    pub fn library(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "jar" | "bundle" | "test-jar" | "maven-plugin" | "ejb"
        )
    }
}

#[derive(Clone)]
pub(super) struct Edge {
    pub key: Key,
    pub version: Option<String>,
    pub scope: Option<String>,
    pub optional: bool,
    pub exclusions: BTreeSet<String>,
}

impl Edge {
    pub fn read(n: Node<'_, '_>, ctx: &ContextData) -> Option<Self> {
        let attr = |s: &str| value(n, s).map(|v| ctx.expand(v));
        let group = attr("groupId")?;
        let artifact = attr("artifactId")?;
        let kind = attr("type").unwrap_or_else(|| "jar".into());
        let classifier = attr("classifier")
            .filter(|v| !v.is_empty())
            .or_else(|| (kind == "test-jar").then(|| "tests".into()));
        if ![&group, &artifact, &kind].into_iter().all(|s| segment(s))
            || !classifier.as_deref().is_none_or(segment)
        {
            return None;
        }
        let mut exclusions = BTreeSet::new();
        if let Some(list) = child(n, "exclusions") {
            for item in list.children().filter(|c| c.has_tag_name("exclusion")) {
                let group = ctx.expand(value(item, "groupId")?);
                let name = ctx.expand(value(item, "artifactId")?);
                if ![&group, &name].into_iter().all(|s| s == "*" || segment(s))
                    || exclusions.len() >= 1024
                {
                    return None;
                }
                exclusions.insert(format!("{group}:{name}"));
            }
        }
        Some(Self {
            key: Key {
                name: format!("{group}:{artifact}"),
                kind,
                classifier,
            },
            version: attr("version"),
            scope: attr("scope"),
            optional: attr("optional").is_some_and(|v| v.eq_ignore_ascii_case("true")),
            exclusions,
        })
    }
}

pub(super) fn excludes(set: &BTreeSet<String>, name: &str) -> bool {
    let Some((group, artifact)) = name.split_once(':') else {
        return true;
    };
    set.contains(name)
        || set.contains("*:*")
        || set.contains(&format!("{group}:*"))
        || set.contains(&format!("*:{artifact}"))
}
