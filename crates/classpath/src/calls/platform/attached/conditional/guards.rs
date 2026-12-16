//! javac can erase the entire body of a literal guard or an inlined
//! constant from a different class. No entry in the runtime graph then
//! points at the discarded method. Keep only source catalog ordinals.
use crate::{archive::Location, catalog::Catalog, roots::Kind};
use anyhow::Result;
use regex::bytes::Regex;
use rivo_core::Budget;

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

/// Source hits only select files. A candidate must still have more name
/// occurrences than binary sites and resolve to the selected overload.
pub(in super::super) fn scan(
    catalog: &Catalog,
    entries: &[&Location],
    budget: &Budget,
) -> Result<Vec<usize>> {
    let condition = Regex::new(
        r"(?-u:\bif\s*\(\s*[(!\s]*(?:false\b|true\b|[A-Z_$][\w$]*(?:\s*\.\s*[\w$]+)+\s*(?:\)|&&|\|\|)))",
    )?;
    let mut hits = Vec::new();
    let mut total = 0;
    for (id, location) in entries.iter().enumerate() {
        budget.check()?;
        let bytes = catalog.archives.content(location, budget)?;
        total += bytes.len();
        if total > SCAN_BYTES {
            break;
        }
        if condition.is_match(&bytes) {
            hits.push(id);
            if hits.len() >= super::super::MAX_FILES {
                break;
            }
        }
    }
    Ok(hits)
}
