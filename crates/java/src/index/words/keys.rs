//! The default IdIndex uses UTF-16 Java String hashes. A case-sensitive
//! query looks up the original key, while each token contributes both its
//! original key and its character-by-character lowercase key.
use super::Snapshot;
use anyhow::{Context, Result, ensure};
use icu_casemap::CaseMapper;
use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory as Category, GeneralCategoryGroup},
};
use rivo_core::Budget;
use rivo_syntax::{JavaText, Lang};

fn start(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic() || matches!(c, '_' | '$');
    }
    let category = CodePointMapData::<Category>::new().get(c);
    GeneralCategoryGroup::Letter.contains(category)
        || matches!(
            category,
            Category::CurrencySymbol | Category::ConnectorPunctuation | Category::LetterNumber
        )
}

fn part(c: char) -> bool {
    if c.is_ascii_alphanumeric() || matches!(c, '_' | '$') {
        return true;
    }
    if matches!(c,'\u{0}'..='\u{8}' | '\u{e}'..='\u{1b}' | '\u{7f}'..='\u{9f}') {
        return true;
    }
    !c.is_ascii()
        && (start(c)
            || matches!(
                CodePointMapData::<Category>::new().get(c),
                Category::DecimalNumber
                    | Category::SpacingMark
                    | Category::NonspacingMark
                    | Category::Format
            ))
}

fn append(hash: u32, c: u16) -> u32 {
    hash.wrapping_mul(31).wrapping_add(u32::from(c))
}

fn hash(text: &str) -> u32 {
    text.encode_utf16().fold(0, append)
}

pub(super) fn query(word: &str) -> Vec<u32> {
    // StringUtil.getWordsIn tests Java chars here, not code points.
    let mut keys: Vec<_> = word
        .split(|c: char| c.len_utf16() != 1 || !part(c))
        .filter(|part| !part.is_empty())
        .map(hash)
        .collect();
    if keys.is_empty() && !word.trim().is_empty() {
        keys.push(hash(word.trim()));
    }
    keys.sort_unstable();
    keys.dedup();
    keys
}

fn token(text: &str, limited: bool, emit: &mut impl FnMut(u32) -> bool) -> bool {
    if limited && text.len() > 100 && text.encode_utf16().nth(100).is_some() {
        return false;
    }
    let (mut exact, mut lower) = (0, 0);
    for c in text.encode_utf16() {
        exact = append(exact, c);
        let folded = if c < 128 {
            u16::from((c as u8).to_ascii_lowercase())
        } else {
            char::from_u32(u32::from(c))
                .map_or(c, |ch| CaseMapper::new().simple_lowercase(ch) as u16)
        };
        lower = append(lower, folded);
    }
    emit(exact) || (exact != lower && emit(lower))
}

// IdTableBuilding scans text, including comments, by code point. The
// lexer instead emits whole Java identifiers, which can contain '$'.
fn scan(
    text: &str,
    code: bool,
    escapes: bool,
    emit: &mut impl FnMut(u32) -> bool,
    budget: &Budget,
) -> Result<bool> {
    let mut begin = None;
    let mut chars = text.char_indices();
    while let Some((at, ch)) = chars.next() {
        if at.is_multiple_of(16384) {
            budget.check()?;
        }
        let letter = if code {
            part(ch)
        } else {
            ch.is_ascii_digit() || (ch != '$' && start(ch))
        };
        if letter {
            begin.get_or_insert(at);
        } else if let Some(from) = begin.take() {
            if token(&text[from..at], !code, emit) {
                return Ok(true);
            }
        } else if escapes && ch == '\\' {
            chars.next();
        }
    }
    Ok(begin.is_some_and(|from| token(&text[from..], !code, emit)))
}

pub(super) fn visit(
    db: &Snapshot,
    path: &str,
    bytes: &[u8],
    mut emit: impl FnMut(u32) -> bool,
    budget: &Budget,
) -> Result<bool> {
    if Lang::for_path(path) != Some(Lang::Java) {
        return scan(
            &String::from_utf8_lossy(bytes),
            false,
            false,
            &mut emit,
            budget,
        );
    }
    let unit = db.unit(db.file(path)?);
    ensure!(
        unit.hash == *blake3::hash(bytes).as_bytes(),
        "Source changed since indexing: {path}. Retry after refreshing"
    );
    let source = std::str::from_utf8(bytes)?;
    let mut at = 0;
    for (span, kind) in unit.java_text() {
        let begin = span.start as usize;
        let end = span.end as usize;
        if begin < at {
            continue;
        }
        let code = source.get(at..begin).context("Invalid Java code range")?;
        let text = source.get(begin..end).context("Invalid Java token range")?;
        if scan(code, true, false, &mut emit, budget)? {
            return Ok(true);
        }
        let stop = match kind {
            JavaText::Character => token(text, false, &mut emit),
            JavaText::String | JavaText::TextBlock | JavaText::Comment => {
                scan(text, false, *kind == JavaText::String, &mut emit, budget)?
            }
        };
        if stop {
            return Ok(true);
        }
        at = end;
    }
    scan(&source[at..], true, false, &mut emit, budget)
}
