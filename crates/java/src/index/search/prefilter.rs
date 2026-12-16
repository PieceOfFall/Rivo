//! Every matching declaration contains the final pattern's literal letters
//! in order, even across camel humps. Testing just their presence (including
//! a second occurrence) cheaply rules out most names before reading any text.
use crate::SymbolId;

#[derive(Clone)]
pub(in crate::index) struct Declarations {
    pub(in crate::index) ids: Vec<SymbolId>,
    mask: u64,
}
impl Declarations {
    pub(in crate::index) fn new(name: &str) -> Self {
        // Unicode folding can turn non-ASCII characters into ASCII. Never
        // exclude these names by looking at bytes alone.
        Self {
            ids: Vec::new(),
            mask: if name.is_ascii() {
                mask(name)
            } else {
                u64::MAX
            },
        }
    }

    pub(super) fn contains(&self, required: u64) -> bool {
        self.mask & required == required
    }
}
impl AsRef<[SymbolId]> for Declarations {
    fn as_ref(&self) -> &[SymbolId] {
        &self.ids
    }
}

pub(super) fn mask(text: &str) -> u64 {
    let mut bits = 0u64;
    for byte in text.bytes() {
        match byte.to_ascii_lowercase() {
            c @ b'a'..=b'z' => {
                let one = 1u64 << (c - b'a');
                bits |= one | ((bits & one) << 26);
            }
            c @ b'0'..=b'9' => bits |= 1u64 << (52 + c - b'0'),
            b'_' => bits |= 1u64 << 62,
            b'$' => bits |= 1u64 << 63,
            // Ignore wildcards, whitespace and all other characters.
            _ => {}
        }
    }
    bits
}
