//! javac can erase the entire body of a literal guard or an inlined
//! constant from a different class. No entry in the runtime graph then
//! points at the discarded method. Keep only source catalog ordinals.
use crate::{archive::Location, catalog::Catalog, roots::Kind};
use anyhow::{Result, ensure};
use regex::bytes::Regex;
use rivo_core::Budget;
use std::collections::{BTreeSet, HashMap};

const SCAN_BYTES: usize = 256 << 20;
const SCAN_FILES: usize = 40_000;

pub(in super::super) fn entries(catalog: &Catalog) -> Vec<&Location> {
    catalog
        .classes
        .iter()
        .filter_map(|(_, loc)| {
            (catalog.archives.roots[loc.root].kind == Kind::SdkSources
                && loc.entry.ends_with(".java"))
            .then_some(loc)
        })
        .take(SCAN_FILES)
        .collect()
}

/// A single pass over src.zip supplies candidates for code and injected
/// Java examples. Do not persist source, project IDs or parsed fragments.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(in crate::calls::platform) struct Scan {
    pub guards: Vec<usize>,
    pub examples: HashMap<String, Vec<usize>>,
}

impl Scan {
    pub(in super::super) fn valid(&self, entries: usize) -> bool {
        let ordered = |ids: &[usize]| {
            ids.len() <= super::super::MAX_FILES
                && ids.last().is_none_or(|id| *id < entries)
                && ids.windows(2).all(|w| w[0] < w[1])
        };
        ordered(&self.guards)
            && self.examples.values().map(Vec::len).sum::<usize>() <= super::MAX_NAMES
            && self.examples.values().all(|v| !v.is_empty() && ordered(v))
    }
}

/// Source hits only select files. A candidate must still have more name
/// occurrences than binary sites and resolve to the selected overload.
pub(in super::super) fn scan(
    catalog: &Catalog,
    entries: &[&Location],
    budget: &Budget,
) -> Result<Scan> {
    let condition = Regex::new(
        r"(?-u:\bif\s*\(\s*[(!\s]*(?:false\b|true\b|[A-Z_$][\w$]*(?:\s*\.\s*[\w$]+)+\s*(?:\)|&&|\|\|)))",
    )?;
    let mut hits = Scan::default();
    let mut names = 0;
    let snippet = memchr::memmem::Finder::new("{@snippet");
    let mut total = 0;
    for (id, location) in entries.iter().enumerate() {
        budget.check()?;
        let bytes = catalog.archives.content(location, budget)?;
        total += bytes.len();
        if total > SCAN_BYTES {
            break;
        }
        if condition.is_match(&bytes) && hits.guards.len() < super::super::MAX_FILES {
            hits.guards.push(id);
        }
        if snippet.find(&bytes).is_none() {
            continue;
        }
        let Ok(source) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let mut words = BTreeSet::new();
        for part in source.split("*/") {
            if let Some((_, comment)) = part.split_once("{@snippet") {
                budget.check()?;
                for word in comment
                    .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
                    .filter(|s| !s.is_empty())
                {
                    if words.insert(word) {
                        names += 1;
                        ensure!(names <= super::MAX_NAMES, "SDK example word limit exceeded");
                    }
                }
            }
        }
        for word in words {
            let list = hits.examples.entry(word.to_owned()).or_default();
            ensure!(
                list.len() < super::super::MAX_FILES,
                "Too many SDK example files"
            );
            list.push(id);
        }
    }
    Ok(hits)
}
