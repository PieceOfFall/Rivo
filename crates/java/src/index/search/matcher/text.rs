//! The matcher compares UTF-16 units, including inside a surrogate pair.
//! Word starts and script transitions operate on complete code points.
//! Keep both operations independent of UTF-8 offsets in the source file.
use icu_casemap::CaseMapper;
use icu_properties::{
    CodePointMapData, CodePointSetData,
    props::{GeneralCategory, GeneralCategoryGroup, Ideographic, Script},
};

pub(super) enum Text<'a> {
    Ascii(&'a [u8]),
    Unicode(&'a [u16]),
}

impl Text<'_> {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Ascii(bytes) => bytes.len(),
            Self::Unicode(units) => units.len(),
        }
    }

    pub(super) fn at(&self, i: usize) -> u16 {
        match self {
            Self::Ascii(bytes) => u16::from(bytes[i]),
            Self::Unicode(units) => units[i],
        }
    }

    fn point(&self, i: usize) -> char {
        let unit = self.at(i);
        if let Some(c) = char::from_u32(u32::from(unit)) {
            return c;
        }
        if (0xd800..=0xdbff).contains(&unit) && i + 1 < self.len() {
            return char::decode_utf16([unit, self.at(i + 1)])
                .next()
                .and_then(Result::ok)
                .unwrap_or(char::REPLACEMENT_CHARACTER);
        }
        char::REPLACEMENT_CHARACTER
    }

    fn previous(&self, i: usize) -> char {
        if i >= 2 && (0xdc00..=0xdfff).contains(&self.at(i - 1)) {
            self.point(i - 2)
        } else {
            scalar(self.at(i - 1))
        }
    }

    pub(super) fn word(&self, i: usize) -> bool {
        let c = self.point(i);
        if c.is_uppercase() {
            let next = i + c.len_utf16();
            return i == 0
                || !self.previous(i).is_uppercase()
                || next < self.len() && self.point(next).is_lowercase();
        }
        if decimal(c) {
            return true;
        }
        if !letter(c) {
            return false;
        }
        i == 0
            || !alphanumeric(self.at(i - 1))
            || (!c.is_ascii() && CodePointSetData::new::<Ideographic>().contains(c))
            || (matches!(self, Self::Unicode(_)) && kana_break(c, self.previous(i)))
    }

    // Each scoring boundary starts a new token. Count individual digits
    // and separators, and leave the last capital of an acronym for a
    // following word. A scan across all matched ranges is linear.
    pub(super) fn next_hump(&self, i: usize) -> usize {
        let first = self.point(i);
        let mut end = i + first.len_utf16();
        if !letter(first) {
            return end;
        }
        if first.is_uppercase() {
            while end < self.len() && self.point(end).is_uppercase() {
                end += self.point(end).len_utf16();
            }
            if end > i + first.len_utf16() {
                return if end < self.len() && letter(self.point(end)) {
                    end - self.previous(end).len_utf16()
                } else {
                    end
                };
            }
        }
        while end < self.len() && letter(self.point(end)) && !self.word(end) {
            end += self.point(end).len_utf16();
        }
        end
    }
}

// Isolated surrogates have no letter, case or digit properties. Use the
// replacement character only for property queries, never for equality.
pub(super) fn scalar(unit: u16) -> char {
    char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER)
}

pub(super) fn letter(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphabetic()
    } else {
        GeneralCategoryGroup::Letter.contains(CodePointMapData::<GeneralCategory>::new().get(c))
    }
}

fn decimal(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_digit()
    } else {
        CodePointMapData::<GeneralCategory>::new().get(c) == GeneralCategory::DecimalNumber
    }
}

pub(super) fn digit(c: u16) -> bool {
    decimal(scalar(c))
}

pub(super) fn alphanumeric(unit: u16) -> bool {
    let c = scalar(unit);
    letter(c) || decimal(c)
}

pub(super) fn upper(c: u16) -> bool {
    scalar(c).is_uppercase()
}

pub(super) fn lower(c: u16) -> bool {
    scalar(c).is_lowercase()
}

fn kana_break(a: char, b: char) -> bool {
    if a.is_ascii() && b.is_ascii() {
        return false;
    }
    let scripts = CodePointMapData::<Script>::new();
    let (x, y) = (scripts.get(a), scripts.get(b));
    x != y
        && x != Script::Common
        && y != Script::Common
        && (matches!(x, Script::Katakana | Script::Hiragana)
            || matches!(y, Script::Katakana | Script::Hiragana))
}

// This pair belongs to the pattern. Applying full case folding to both
// strings changes membership (e.g. Kelvin sign vs ordinary K).
#[derive(Clone, Copy)]
pub(super) struct Pair(u16, u16);

impl Pair {
    pub fn new(unit: u16) -> Self {
        if unit < 128 {
            let c = unit as u8;
            return Self(
                u16::from(c.to_ascii_lowercase()),
                u16::from(c.to_ascii_uppercase()),
            );
        }
        let Some(c) = char::from_u32(u32::from(unit)) else {
            return Self(unit, unit);
        };
        let case = CaseMapper::new();
        Self(
            case.simple_lowercase(c) as u16,
            case.simple_uppercase(c) as u16,
        )
    }

    pub fn accepts(self, actual: u16) -> bool {
        actual == self.0 || actual == self.1
    }
}

// charEquals accepts the original unit too (titlecase is neither entry).
pub(super) fn char_equals(actual: u16, wanted: u16) -> bool {
    actual == wanted || Pair::new(wanted).accepts(actual)
}

// indexOfIgnoreCase has a fast path selected by the *pattern* unit.
pub(super) fn occurrence(actual: u16, wanted: u16) -> bool {
    if wanted < 128 {
        actual < 128 && (actual as u8).eq_ignore_ascii_case(&(wanted as u8))
    } else {
        ignore_case(actual, wanted)
    }
}

// Kotlin CharsKt.equals(char, char, true) compares upper, then lower(upper).
// Unpaired surrogates may match only identical UTF-16 units.
pub(super) fn ignore_case(a: u16, b: u16) -> bool {
    if a == b {
        return true;
    }
    if a < 128 && b < 128 {
        return (a as u8).eq_ignore_ascii_case(&(b as u8));
    }
    match (char::from_u32(a.into()), char::from_u32(b.into())) {
        (Some(a), Some(b)) => fold(a) == fold(b),
        _ => false,
    }
}

pub(in crate::index::search) fn fold(c: char) -> char {
    let case = CaseMapper::new();
    case.simple_lowercase(case.simple_uppercase(c))
}
