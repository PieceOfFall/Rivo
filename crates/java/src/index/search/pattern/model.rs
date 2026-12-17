//! Transformation of input in the MCP view and the two item providers.
//! Each stage may consume one class-model marker. A proxy with only the
//! separator list (the direct reference probe) does not transform input.
use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory as Category, GeneralCategoryGroup},
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Model {
    Class,
    Symbol,
}

impl Model {
    pub(super) fn separators(self) -> &'static [char] {
        match self {
            Self::Class => &['$', '.'],
            Self::Symbol => &['#', '$', '.'],
        }
    }

    pub(super) fn strip(self, text: &str) -> &str {
        match self {
            Self::Class => text.strip_prefix('@').unwrap_or(text),
            Self::Symbol => text,
        }
    }

    // Ignore a single final occurrence of each separator, independently.
    pub(super) fn short(self, raw: &str) -> &str {
        let start = self
            .separators()
            .iter()
            .filter_map(|&separator| raw.strip_suffix(separator).unwrap_or(raw).rfind(separator))
            .max()
            .map_or(0, |i| i + 1);
        &raw[start..]
    }

    pub(super) fn full(self, raw: &str) -> String {
        format!("*{}", raw.replace(self.separators(), "*\0*"))
    }

    pub(super) fn normalize_exact(self, raw: &str) -> Option<String> {
        // String.stripTrailing uses Character.isWhitespace. Non-breaking
        // spaces are retained and the ASCII file separators are removed.
        let raw = raw.trim_end_matches(|c| {
            matches!(c, '\u{1c}'..='\u{1f}')
                || (c.is_whitespace()
                    && !matches!(c, '\u{85}' | '\u{a0}' | '\u{2007}' | '\u{202f}'))
        });
        (!raw.contains('*') && raw.contains(self.separators()))
            .then(|| raw.replace(self.separators(), "\0"))
    }

    pub(super) fn exact(self, raw: &str, transformed: &str) -> Option<String> {
        let before = self.strip(raw).split('(').next()?;
        (self.short(before) == self.short(transformed))
            .then(|| self.normalize_exact(transformed))?
    }
}

pub(super) fn decorate(raw: &str) -> String {
    if raw
        .trim_matches(|c| c <= ' ')
        .encode_utf16()
        .nth(1)
        .is_some()
    {
        format!("*{raw}")
    } else {
        raw.to_owned()
    }
}

// The preceding value is a Java char, including when it is an unpaired
// surrogate. The provider treats its universal separator specially.
fn identifier_part(c: char) -> bool {
    if c.len_utf16() > 1 {
        return false;
    }
    let category = CodePointMapData::<Category>::new().get(c);
    GeneralCategoryGroup::Letter.contains(category)
        || matches!(
            category,
            Category::CurrencySymbol
                | Category::ConnectorPunctuation
                | Category::LetterNumber
                | Category::DecimalNumber
                | Category::SpacingMark
                | Category::NonspacingMark
                | Category::Format
        )
        || matches!(c,'\u{1}'..='\u{8}' | '\u{e}'..='\u{1b}' | '\u{7f}'..='\u{9f}')
}

pub(super) fn exact_suffix(pattern: &str, normalized: &str) -> bool {
    normalized
        .strip_suffix(pattern)
        .is_some_and(|left| left.chars().next_back().is_none_or(|c| !identifier_part(c)))
}

#[cfg(test)]
mod tests;
