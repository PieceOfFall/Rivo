//! The IDEA name index enumerates distinct spellings before sorting hits.
//! Two spellings equal under case folding can retain that enumeration order.
//! Model a fresh file index only for that tie, independent of archive order,
//! the Rust hash seed and the user's previous IDE indexing history.
use rivo_syntax::{Kind, Unit};
use std::collections::HashMap;

type Positions<'a> = HashMap<&'a str, usize>;

/// Share a finite allowance across all tied files in a single query. Charge
/// each visited symbol, identifier byte and probe, including resizes.
pub(super) struct FileOrder<'a> {
    remaining: usize,
    files: HashMap<u32, Option<Positions<'a>>>,
}

impl<'a> FileOrder<'a> {
    pub(super) fn new() -> Self {
        Self {
            remaining: 256 << 10,
            files: HashMap::new(),
        }
    }

    pub(super) fn positions(&mut self, file: u32, unit: &'a Unit) -> Option<&Positions<'a>> {
        self.files
            .entry(file)
            .or_insert_with(|| positions(unit, &mut self.remaining))
            .as_ref()
    }
}

// Java string hashes operate on UTF-16 code units. Mix with the conventional
// 32-bit golden-ratio multiplier before masking to a power-of-two table.
fn mixed_hash(name: &str) -> usize {
    let hash = super::super::contributors::java_hash(name);
    let mixed = hash.wrapping_mul(0x9e37_79b9);
    (mixed ^ (mixed >> 16)) as usize
}

fn insert<'a>(slots: &mut [Option<&'a str>], name: &'a str, left: &mut usize) -> Option<bool> {
    let mask = slots.len() - 1;
    let mut index = mixed_hash(name) & mask;
    loop {
        *left = left.checked_sub(1)?;
        match slots[index] {
            Some(value) if value == name => return Some(false),
            Some(_) => index = (index + 1) & mask,
            None => {
                slots[index] = Some(name);
                return Some(true);
            }
        }
    }
}

fn positions<'a>(unit: &'a Unit, left: &mut usize) -> Option<Positions<'a>> {
    // The file's other methods affect iteration order, even when their
    // names do not match the query. Each overloaded spelling takes one slot.
    if unit.symbols.len() > 16_384 {
        return None;
    }
    *left = left.checked_sub(unit.symbols.len())?;
    let mut slots = vec![None; 32];
    let mut distinct = 0;
    for symbol in &unit.symbols {
        if symbol.kind != Kind::Method {
            continue;
        }
        *left = left.checked_sub(symbol.name.len())?;
        if !insert(&mut slots, &symbol.name, left)? {
            continue;
        }
        distinct += 1;
        if distinct * 4 > slots.len() * 3 {
            let mut larger = vec![None; slots.len() * 2];
            for prior in slots.into_iter().rev().flatten() {
                insert(&mut larger, prior, left)?;
            }
            slots = larger;
        }
    }
    Some(
        slots
            .into_iter()
            .enumerate()
            .filter_map(|(i, entry)| entry.map(|name| (name, i)))
            .collect(),
    )
}
