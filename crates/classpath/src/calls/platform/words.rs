//! Intern the SDK graph's repeated names and descriptors without one
//! allocation per string. A hash hit is only a candidate until text equality.
use anyhow::{Result, ensure};
use hashbrown::HashTable;
use serde::{Deserialize, Serialize};
use std::hash::{BuildHasher, RandomState};

pub(super) const MAX_NAMES: usize = 750_000;
const MAX_BYTES: usize = 32 << 20;

#[derive(Default)]
pub(super) struct Words {
    names: Names,
    ids: HashTable<u32>,
    hash: RandomState,
}

impl Words {
    pub fn intern(&mut self, text: &str) -> Result<u32> {
        let hash = self.hash.hash_one(text);
        if let Some(&id) = self.ids.find(hash, |&id| self.names.text(id) == text) {
            return Ok(id);
        }
        let names = &mut self.names;
        ensure!(
            names.len() < MAX_NAMES && text.len() <= MAX_BYTES - names.data.len(),
            "SDK call names exceed budget"
        );
        let id = names.len() as u32;
        names.data.push_str(text);
        names.ends.push(names.data.len() as u32);
        self.ids
            .insert_unique(hash, id, |&id| self.hash.hash_one(names.text(id)));
        Ok(id)
    }

    pub fn finish(mut self) -> Names {
        self.names.data.shrink_to_fit();
        self.names.ends.shrink_to_fit();
        self.names
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Names {
    data: String,
    ends: Vec<u32>,
}

impl Names {
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn text(&self, id: u32) -> &str {
        let i = id as usize;
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.data[start..self.ends[i] as usize]
    }

    pub fn valid(&self) -> bool {
        self.len() <= MAX_NAMES
            && self.data.len() <= MAX_BYTES
            && self.ends.last().copied().unwrap_or_default() as usize == self.data.len()
            && self.ends.is_sorted()
            && self
                .ends
                .iter()
                .all(|&end| self.data.is_char_boundary(end as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::{Names, Words};

    #[test]
    fn resizing_and_reloading_preserve_empty_and_non_ascii_words() {
        let mut words = Words::default();
        for i in 0..2_000 {
            assert_eq!(words.intern(&format!("容器/内容{i}")).unwrap(), 2 * i);
            assert_eq!(
                words.intern(if i == 0 { "" } else { "()" }).unwrap(),
                if i == 0 { 1 } else { 3 }
            );
            if i > 1 {
                words.intern(&format!("other{i}")).unwrap();
            }
        }
        let encoded = postcard::to_allocvec(&words.finish()).unwrap();
        let loaded: Names = postcard::from_bytes(&encoded).unwrap();
        assert!(loaded.valid());
        assert_eq!(loaded.text(1), "");
        for i in 0..2_000 {
            assert_eq!(loaded.text(2 * i), format!("容器/内容{i}"));
        }
    }

    #[test]
    fn cache_checks_all_boundaries_before_looking_up_names() {
        for ends in [vec![0, 1, 4], vec![3, 0, 4], vec![3], vec![5], vec![]] {
            let names = Names {
                data: "用A".into(),
                ends,
            };
            assert!(!names.valid());
        }
    }
}
