//! Compact binary directory for one revision of a JAR. Store each archive
//! path once, even when several source sets depend on this revision. Hashes
//! only narrow the search. Check the complete JVM name on every hit.
use crate::{archive, roots::Root};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use std::hash::{DefaultHasher, Hash, Hasher};

pub(super) const MAX_BYTES: usize = 64 << 20;
pub(super) const MAX_CLASSES: usize = 400_000;

pub(super) fn key(name: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    name.hash(&mut hash);
    hash.finish()
}

struct Entry {
    key: u64,
    start: u32,
    end: u32,
}

#[derive(Default)]
pub(super) struct Directory {
    pub(super) versions: std::sync::OnceLock<super::library::Versions>,
    raw: String,
    entries: Vec<Entry>,
    filter: Vec<u64>,
}

impl Directory {
    pub fn read(root: &Root, budget: &Budget) -> Result<Self> {
        budget.check()?;
        let mut result = Self::default();
        let Ok(archive) = archive::load(root, budget) else {
            // An unreadable dependency cannot supply class declarations.
            return Ok(result);
        };
        for (n, raw) in archive.file_names_raw().enumerate() {
            if n % 1024 == 0 {
                budget.check()?;
            }
            let Ok(path) = std::str::from_utf8(raw) else {
                continue;
            };
            let Some(stem) = path.strip_suffix(".class") else {
                continue;
            };
            if path.len() > 2048
                || path.starts_with("META-INF/")
                || path.starts_with("BOOT-INF/")
                || stem.ends_with("module-info")
                || stem.ends_with("package-info")
                || stem
                    .rsplit('$')
                    .next()
                    .is_some_and(|p| p.starts_with(|c: char| c.is_ascii_digit()))
            {
                continue;
            }
            ensure!(
                result.entries.len() < MAX_CLASSES && result.raw.len() + path.len() <= MAX_BYTES,
                "Dependency archive exceeds limits"
            );
            let start = result.raw.len() as u32;
            result.raw.push_str(path);
            result.entries.push(Entry {
                key: key(&stem.replace(['/', '$'], ".")),
                start,
                end: result.raw.len() as u32,
            });
        }
        result.entries.sort_unstable_by_key(|e| (e.key, e.start));
        result.entries.shrink_to_fit();
        result.raw.shrink_to_fit();
        // Eight bits per entry for a cheap negative test across long classpaths.
        result.filter = vec![0; result.entries.len().div_ceil(8)];
        for entry in &result.entries {
            let (word, bit) = result.bit(entry.key);
            result.filter[word] |= bit;
        }
        Ok(result)
    }

    fn bit(&self, hash: u64) -> (usize, u64) {
        ((hash >> 6) as usize % self.filter.len(), 1 << (hash & 63))
    }

    pub fn get(&self, hash: u64, name: &str) -> Option<&str> {
        if self.filter.is_empty() {
            return None;
        }
        let (word, bit) = self.bit(hash);
        if self.filter[word] & bit == 0 {
            return None;
        }
        let start = self.entries.partition_point(|e| e.key < hash);
        self.entries[start..]
            .iter()
            .take_while(|e| e.key == hash)
            .map(|e| &self.raw[e.start as usize..e.end as usize])
            .find(|path| {
                path[..path.len() - 6]
                    .bytes()
                    .map(|c| match c {
                        b'/' | b'$' => b'.',
                        c => c,
                    })
                    .eq(name.bytes())
            })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn bytes(&self) -> usize {
        self.raw.capacity()
            + self.entries.capacity() * size_of::<Entry>()
            + self.filter.capacity() * size_of::<u64>()
    }
}
