//! Index declaration ranges once per Java file. Statement comments
//! still use the nearest PSI statement, never this interval lookup.
use super::{Ranges, java_ids};
use anyhow::Result;
use rivo_core::Budget;

// A short prefix scan costs less than building and searching a second table
// for the common case of a handful of @SuppressWarnings annotations.
const INDEX_FROM: usize = 32;

#[derive(Default)]
pub(super) struct Declarations {
    entries: Ranges,
    // Number of entries up to and including the closest earlier declaration
    // that ends strictly later. Zero means that no such declaration exists.
    longer: Box<[usize]>,
}

impl Declarations {
    pub(super) fn build(mut entries: Ranges, budget: &Budget) -> Result<Self> {
        entries.sort_unstable_by_key(|(range, _)| range.start);
        if entries.len() < INDEX_FROM {
            return Ok(Self {
                entries,
                longer: Box::default(),
            });
        }
        let mut longer = Vec::with_capacity(entries.len());
        for (i, (range, _)) in entries.iter().enumerate() {
            if i.is_multiple_of(256) {
                budget.check()?;
            }
            let mut before = i;
            while before > 0 && entries[before - 1].0.end <= range.end {
                before = longer[before - 1];
            }
            longer.push(before);
        }
        Ok(Self {
            entries,
            longer: longer.into_boxed_slice(),
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn covers(&self, byte: usize, id: &str) -> bool {
        if self.longer.is_empty() {
            return self
                .entries
                .iter()
                .take_while(|(range, _)| range.start <= byte)
                .any(|(range, list)| range.contains(&byte) && java_ids(list, id));
        }
        let mut before = self
            .entries
            .partition_point(|(range, _)| range.start <= byte);
        while before > 0 {
            let i = before - 1;
            let (range, list) = &self.entries[i];
            if range.end <= byte {
                // The intervening entries ended no later than this one.
                before = self.longer[i];
            } else if java_ids(list, id) {
                return true;
            } else {
                // The same range may hold more IDs. Keep checking all
                // containing declarations, even if their ends coincide.
                before = i;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn lookup_preserves_all_covering_ids_including_crossing_intervals() -> Result<()> {
        let budget = Budget::seconds(5);
        for size in [0, 1, INDEX_FROM - 1, INDEX_FROM, INDEX_FROM + 1, 129] {
            let mut ranges = Ranges::new();
            for i in 0..size {
                let first = (i * 23) % 97;
                let last = (i * 41 + 17) % 97;
                let list = ["unchecked", "rawtypes, unused", "deprecation", "other"][i % 4];
                ranges.push((first.min(last)..first.max(last), Arc::from(list)));
            }
            let indexed = Declarations::build(ranges.clone(), &budget)?;
            assert_eq!(indexed.longer.is_empty(), size < INDEX_FROM);
            for byte in 0..=98 {
                for id in [
                    "UNCHECKED_WARNING",
                    "RawUseOfParameterizedType",
                    "unused",
                    "Deprecation",
                    "other",
                    "missing",
                ] {
                    let expected = ranges
                        .iter()
                        .any(|(r, list)| r.contains(&byte) && java_ids(list, id));
                    assert_eq!(indexed.covers(byte, id), expected, "{size} {byte} {id}");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn previous_siblings_can_be_skipped_without_losing_the_outer_scope() -> Result<()> {
        let mut ranges: Ranges = vec![(0..10_000, Arc::from("unchecked"))];
        for start in (1..8192).step_by(4) {
            ranges.push((start..start + 3, Arc::from("deprecation")));
            ranges.push((start..start + 3, Arc::from("RawUseOfParameterized")));
        }
        let indexed = Declarations::build(ranges, &Budget::seconds(5))?;
        assert!(indexed.covers(8191, "SafeVarargsDetector"));
        assert!(indexed.covers(8191, "Deprecation"));
        assert!(indexed.covers(8191, "RawUseOfParameterizedType"));
        assert!(!indexed.covers(8192, "Deprecation"));
        assert!(!indexed.covers(8192, "RawUseOfParameterizedType"));
        assert!(indexed.covers(8192, "SafeVarargsDetector"));
        assert!(!indexed.covers(10_000, "SafeVarargsDetector"));
        Ok(())
    }
}
