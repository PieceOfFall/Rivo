//! Enhanced library search treats plain identifiers as substrings. Do not
//! change the IDE's matcher or project name indexes to get this behavior.
//! Wildcards, annotation patterns and nested-class syntax use the shared plan.
use super::{LocalRank, Model, SymbolRank};
use std::cmp::Reverse;

pub(super) struct Literal<'a> {
    raw: &'a str,
    folded: String,
    last: &'a str,
}

impl<'a> Literal<'a> {
    pub(super) fn new(raw: &'a str) -> Option<Self> {
        if raw.is_empty() || raw.contains(['*', '?', '@', '#', '$', '(', ')', ' ', '\t']) {
            return None;
        }
        let last = raw.rsplit('.').next().filter(|s| !s.is_empty())?;
        Some(Self {
            raw,
            folded: raw.to_lowercase(),
            last,
        })
    }

    fn short(&self) -> &str {
        self.folded.rsplit('.').next().unwrap()
    }

    pub(super) fn local(&self, name: &str) -> Option<LocalRank> {
        let needle = self.short();
        let exact = self.last == name;
        let found = exact
            || if name.is_ascii() {
                name.as_bytes()
                    .windows(needle.len())
                    .any(|part| part.eq_ignore_ascii_case(needle.as_bytes()))
            } else {
                name.to_lowercase().contains(needle)
            };
        found.then(|| LocalRank::literal(u8::from(!exact)))
    }

    pub(super) fn class(&self, name: &str, fqn: &str) -> Option<SymbolRank> {
        let text = if self.raw.contains('.') { fqn } else { name };
        let quality = if text == self.raw {
            0
        } else {
            let lower = text.to_lowercase();
            if lower == self.folded {
                1
            } else if lower.starts_with(&self.folded) {
                2
            } else if lower.contains(&self.folded) {
                3
            } else {
                return None;
            }
        };
        Some(SymbolRank::new(
            Model::Class,
            LocalRank::literal(quality),
            name,
            (quality != 0, Reverse(0)),
            fqn.to_owned(),
            true,
            false,
        ))
    }

    /// Rank exact spellings first, then group hits by declaring class.
    /// A qualified member lookup takes a complete owner name or short name.
    pub(super) fn member(&self, rank: LocalRank, fqn: &str) -> Option<SymbolRank> {
        let (owner, _) = fqn.rsplit_once('.')?;
        if let Some((wanted, _)) = self.folded.rsplit_once('.') {
            let actual = if wanted.contains('.') {
                owner
            } else {
                owner.rsplit('.').next()?
            };
            if actual.to_lowercase() != wanted {
                return None;
            }
        }
        Some(SymbolRank::new(
            Model::Symbol,
            rank,
            owner,
            (false, Reverse(0)),
            fqn.to_owned(),
            false,
            false,
        ))
    }
}
