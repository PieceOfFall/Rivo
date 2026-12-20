//! Lazy postings for the structural Java inspection. Keys and locations are
//! local to a source snapshot. Classpath attachments are never added here.
use super::{Snapshot, Source};
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::JavaFragment;
use std::sync::{Arc, OnceLock};

type Posting = (u32, u32, u32);
type Bucket = Vec<Posting>;
pub(super) type Index = Arc<OnceLock<Box<[Bucket]>>>;

pub struct FragmentMatches<'a> {
    files: &'a [Source],
    buckets: &'a [Bucket],
}

impl FragmentMatches<'_> {
    pub fn get(&self, key: u32) -> impl Iterator<Item = (u32, JavaFragment)> + '_ {
        let bucket = &self.buckets[key as u8 as usize];
        let from = bucket.partition_point(|&(k, ..)| k < key);
        bucket[from..]
            .iter()
            .take_while(move |&&(k, ..)| k == key)
            .map(|&(_, file, index)| {
                (
                    file,
                    self.files[file as usize].unit.java_fragments[index as usize],
                )
            })
    }
}

impl Snapshot {
    pub fn fragment_matches(&self, budget: &Budget) -> Result<FragmentMatches<'_>> {
        let buckets = if let Some(index) = self.fragments.get() {
            index
        } else {
            // Bound each sort and leave cancellation points between buckets.
            let mut buckets = vec![Vec::new(); 256].into_boxed_slice();
            for (file, source) in self.files.iter().enumerate() {
                budget.check()?;
                for (i, fragment) in source.unit.java_fragments.iter().enumerate() {
                    let key = fragment.key;
                    buckets[key as u8 as usize].push((key, file as u32, i as u32));
                }
            }
            for bucket in &mut buckets {
                budget.check()?;
                bucket.sort_unstable();
            }
            self.fragments.get_or_init(|| buckets)
        };
        Ok(FragmentMatches {
            files: &self.files,
            buckets,
        })
    }
}
