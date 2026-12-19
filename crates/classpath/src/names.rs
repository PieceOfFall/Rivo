//! Immutable class names stay in declaration lookup order. The optional
//! folded buffer narrows substring searches without per-class allocations.
use super::archive::Location;
use anyhow::Result;
use memchr::memmem;
use rivo_core::Budget;
use std::{collections::BTreeMap, sync::OnceLock};

type Entry = (String, Location);
const MAX_FOLDED: usize = 8 << 20;

pub(super) struct Names {
    entries: Vec<Entry>,
    folded: OnceLock<Option<Folded>>,
}

struct Folded {
    text: String,
    offsets: Vec<u32>,
}

impl Folded {
    fn build(entries: &[Entry], budget: &Budget) -> Result<Option<Self>> {
        let bytes = entries.iter().map(|(s, _)| s.len() + 1).sum::<usize>();
        let text_limit =
            MAX_FOLDED.saturating_sub(std::mem::size_of::<u32>() * (entries.len() + 1));
        if bytes > text_limit {
            return Ok(None);
        }
        let mut text = String::with_capacity(bytes);
        let mut offsets = Vec::with_capacity(entries.len() + 1);
        for (n, (name, _)) in entries.iter().enumerate() {
            if n % 1024 == 0 {
                budget.check()?
            }
            offsets.push(text.len() as u32);
            if name.is_ascii() {
                let offset = text.len();
                text.push_str(name);
                text[offset..].make_ascii_lowercase();
            } else {
                let lower = name.to_lowercase();
                text.push_str(&lower);
            }
            text.push('\n');
            if text.len() > text_limit {
                return Ok(None);
            }
        }
        text.shrink_to_fit();
        offsets.push(text.len() as u32);
        Ok(Some(Self { text, offsets }))
    }
}

impl Names {
    pub fn new(source: BTreeMap<String, Location>) -> Self {
        Self {
            entries: source.into_iter().collect(),
            folded: OnceLock::new(),
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Location)> {
        self.entries.iter().map(|(name, loc)| (name, loc))
    }
    pub fn has_package(&self, name: &str) -> bool {
        let prefix = format!("{name}.");
        let i = self
            .entries
            .partition_point(|(n, _)| n.as_str() < prefix.as_str());
        self.entries
            .get(i)
            .is_some_and(|(n, _)| n.starts_with(&prefix))
    }
    pub fn get(&self, name: &str) -> Option<&Location> {
        self.get_key_value(name).map(|(_, loc)| loc)
    }
    pub fn get_key_value(&self, name: &str) -> Option<(&String, &Location)> {
        let n = self
            .entries
            .binary_search_by(|(key, _)| key.as_str().cmp(name))
            .ok()?;
        let (key, loc) = &self.entries[n];
        Some((key, loc))
    }
    pub fn candidates<'a>(
        &'a self,
        needle: &str,
        budget: &Budget,
        mut visit: impl FnMut(&'a String, &'a Location),
    ) -> Result<()> {
        budget.check()?;
        let index = if needle.len() >= 3
            && self.entries.len() > 256
            && needle.is_ascii()
            && !needle.contains('\n')
        {
            if self.folded.get().is_none() {
                let built = Folded::build(&self.entries, budget)?;
                self.folded.get_or_init(move || built);
            }
            self.folded.get().and_then(Option::as_ref)
        } else {
            None
        };
        let Some(index) = index else {
            for (n, (name, loc)) in self.entries.iter().enumerate() {
                if n % 1024 == 0 {
                    budget.check()?
                }
                visit(name, loc);
            }
            return Ok(());
        };
        let finder = memmem::Finder::new(needle.as_bytes());
        let mut cursor = 0;
        let mut count = 0;
        while let Some(n) = finder.find(&index.text.as_bytes()[cursor..]) {
            if count % 256 == 0 {
                budget.check()?
            }
            count += 1;
            let next = index
                .offsets
                .partition_point(|offset| *offset as usize <= cursor + n);
            let (name, loc) = &self.entries[next - 1];
            visit(name, loc);
            cursor = index.offsets[next] as usize;
        }
        budget.check()
    }
}
