//! Stable public Java SE reference conversions. The generator already
//! followed every superclass path per release. Calls perform two name
//! lookups and a short binary search, with no archive I/O after first use.
use super::table::INDEX;
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashMap,
    io::{Cursor, Read},
    sync::LazyLock,
};
use zip::ZipArchive;

struct Type {
    available: u32,
    incomplete: u32,
    ancestors: Box<[(u16, u32)]>,
}

struct Hierarchy {
    names: HashMap<Box<str>, u16>,
    classes: Vec<Type>,
    nested: HashMap<Box<str>, Vec<Box<str>>>,
}

fn mask(text: &str) -> Result<u32> {
    Ok(u32::from_str_radix(text, 16)?)
}

impl Hierarchy {
    fn load() -> Result<Self> {
        let mut archive = ZipArchive::new(Cursor::new(INDEX))?;
        let mut text = String::new();
        archive
            .by_name("hierarchy.txt")?
            .take(2 << 20)
            .read_to_string(&mut text)?;
        ensure!(
            text.len() < 2 << 20 && text.ends_with('\n'),
            "Invalid Java SE hierarchy"
        );
        let mut names = HashMap::new();
        let mut classes = Vec::new();
        for line in text.lines() {
            let mut parts = line.split_ascii_whitespace();
            let name = parts.next().context("Missing JVM type")?;
            let available = mask(parts.next().context("Missing version mask")?)?;
            let incomplete = mask(parts.next().context("Missing visibility mask")?)?;
            let mut parents = Vec::new();
            for word in parts {
                let (id, versions) = word.split_once(':').context("Invalid ancestor")?;
                parents.push((id.parse::<u16>()?, mask(versions)?));
            }
            ensure!(
                parents.windows(2).all(|pair| pair[0].0 < pair[1].0),
                "Invalid ancestor ordering"
            );
            let index = u16::try_from(classes.len())?;
            ensure!(
                names.insert(Box::<str>::from(name), index).is_none(),
                "Duplicate platform type"
            );
            if let Some(short) = name.strip_prefix("java.lang.").filter(|s| !s.contains('.')) {
                names.insert(short.into(), index);
            }
            classes.push(Type {
                available,
                incomplete,
                ancestors: parents.into_boxed_slice(),
            });
        }
        ensure!(
            classes.iter().all(|t| t
                .ancestors
                .last()
                .is_none_or(|(id, _)| usize::from(*id) < classes.len())),
            "Dangling platform type"
        );
        let mut nested = HashMap::<Box<str>, Vec<Box<str>>>::new();
        for name in names.keys() {
            if let Some((owner, short)) = name.rsplit_once('.')
                && names.contains_key(owner)
            {
                nested.entry(short.into()).or_default().push(owner.into());
            }
        }
        Ok(Self {
            names,
            classes,
            nested,
        })
    }

    fn assignable(&self, from: &str, to: &str, release: Option<u16>) -> Option<bool> {
        let left = *self.names.get(from)?;
        let right = *self.names.get(to)?;
        let source = &self.classes[usize::from(left)];
        let target = &self.classes[usize::from(right)];
        let available = source.available & target.available;
        let selected = match release {
            None => available,
            Some(v @ 8..=25) => available & (1u32 << v),
            _ => return None,
        };
        if selected == 0 {
            return None;
        }
        if left == right || to == "java.lang.Object" || to == "Object" {
            return Some(true);
        }
        let active = source
            .ancestors
            .binary_search_by_key(&right, |p| p.0)
            .ok()
            .map_or(0, |i| source.ancestors[i].1);
        if active & selected == selected {
            Some(true)
        } else if (active | source.incomplete) & selected == 0 {
            Some(false)
        } else {
            None
        }
    }
}

static RELATIONS: LazyLock<Option<Hierarchy>> = LazyLock::new(|| Hierarchy::load().ok());

/// Known stable platform name in at least one supported release. Useful for
/// resolving on-demand imports before checking availability for a target.
pub fn is_platform_type(name: &str) -> bool {
    RELATIONS
        .as_ref()
        .is_some_and(|types| types.names.contains_key(name))
}

/// Enclosing classes of public member types with this simple name.
pub fn member_type_owners(short: &str) -> &'static [Box<str>] {
    RELATIONS
        .as_ref()
        .and_then(|types| types.nested.get(short))
        .map_or(&[], Vec::as_slice)
}

/// Stable java and javax reference types, with short names for java.lang.
/// No result for unknown types, incomplete paths or a relationship that
/// changed during the considered releases. Array conversion is caller-owned.
pub fn reference_assignable(from: &str, to: &str, release: Option<u16>) -> Option<bool> {
    fn plausible(name: &str) -> bool {
        name.starts_with("java.")
            || name.starts_with("javax.")
            || (!name.contains('.') && name.starts_with(char::is_uppercase))
    }
    if !plausible(from) || !plausible(to) {
        return None;
    }
    RELATIONS.as_ref()?.assignable(from, to, release)
}
