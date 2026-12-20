//! Java DuplicatedCode. Index membership, paired window expansion, the
//! inspection threshold and final module scope are distinct operations.
mod join;
mod scope;

use crate::{Collector, Severity};
use anyhow::Result;
use join::{Candidate, Site};
use rivo_classpath::CheckClasspath;
use rivo_java::Snapshot;
pub(crate) use scope::Settings;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

const ID: &str = "DuplicatedCode";
const TOO_MANY: usize = 200;

impl Collector<'_> {
    pub(super) fn duplicates(
        &mut self,
        db: &Snapshot,
        file: u32,
        classpath: &CheckClasspath,
    ) -> Result<()> {
        let settings = &self.profile.duplicates;
        let unit = db.unit(file);
        if unit.java_fragments.is_empty()
            || !settings.enabled
            || !self
                .profile
                .level(ID, Severity::WeakWarning)
                .is_some_and(|level| level >= self.minimum)
        {
            return Ok(());
        }
        let mut scope = scope::ScopeFilter::new(db, file, classpath, settings);
        if scope.accepts(file).is_none() {
            return Ok(());
        }
        let index = db.fragment_matches(self.budget)?;
        let mut groups = BTreeMap::<u32, Vec<Candidate>>::new();
        let mut singles = Vec::new();
        let mut occurrences = HashMap::new();
        for (number, &part) in unit.java_fragments.iter().enumerate() {
            if number.is_multiple_of(64) {
                self.budget.check()?;
            }
            if part.parent == 0 && part.weight < settings.min_weight {
                continue;
            }
            let sites = match occurrences.entry(part.key) {
                std::collections::hash_map::Entry::Occupied(value) => value.into_mut(),
                std::collections::hash_map::Entry::Vacant(value) => {
                    let mut matches = Vec::new();
                    for (i, (f, fragment)) in index.get(part.key).enumerate() {
                        if i > 0 && i.is_multiple_of(256) {
                            self.budget.check()?;
                        }
                        if scope.accepts(f).is_some() {
                            matches.push(Site {
                                file: f,
                                part: fragment,
                            });
                            if matches.len() == TOO_MANY {
                                matches.clear();
                                break;
                            }
                        }
                    }
                    value.insert(matches)
                }
            };
            if sites.len() < 2 {
                continue;
            }
            let peers: Vec<_> = sites
                .iter()
                .copied()
                .filter(|peer| {
                    peer.file != file || part.end < peer.part.start || part.start > peer.part.end
                })
                .collect();
            if peers.is_empty() {
                continue;
            }
            let candidate = Candidate {
                main: Site { file, part },
                peers,
            };
            if part.parent == 0 {
                singles.push(candidate);
            } else {
                groups.entry(part.parent).or_default().push(candidate);
            }
        }
        let mut merged = Vec::new();
        for (_, windows) in groups {
            self.budget.check()?;
            join::unite(windows, &mut merged);
        }
        merged.extend(singles);
        merged.retain(|c| {
            c.main.part.weight >= settings.min_weight
                && c.peers.len() + 1 >= settings.min_occurrences
        });
        // Longest range first for equal starts. A running rightmost end
        // eliminates equal or nested ranges without quadratic containment tests.
        merged.sort_by_key(|c| (c.main.part.start, Reverse(c.main.part.end)));
        let mut through = 0;
        for candidate in merged {
            let part = candidate.main.part;
            if part.end <= through {
                continue;
            }
            through = part.end;
            if !candidate
                .peers
                .iter()
                .any(|peer| scope.accepts(peer.file) == Some(true))
            {
                continue;
            }
            let start = self.lines.position(part.start as usize)?;
            let end = self.lines.position(part.end as usize)?;
            let lines = end.line - start.line + 1;
            self.add(
                start,
                Severity::WeakWarning,
                Some(ID),
                format!("Duplicated code fragment ({lines} lines long)"),
            );
        }
        Ok(())
    }
}
