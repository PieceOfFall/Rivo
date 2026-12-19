//! Java Unicode escapes in identifiers (JLS 3.3 and 3.8). A grammar retry
//! substitutes only the leading backslash of an eligible escape, retaining
//! raw span lengths. The index stores the decoded name, never the substitute.
use crate::{Expr, Unit};
use anyhow::Result;
use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory as Category, GeneralCategoryGroup},
};
use rivo_core::Budget;
use std::borrow::Cow;

/// Character.isJavaIdentifierStart on an entire code point.
pub fn java_identifier_start(c: char) -> bool {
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

pub fn java_keyword(name: &str) -> bool {
    const KEYWORDS: &str = "abstract assert boolean break byte case catch char class const continue default do double else enum extends final finally float for goto if implements import instanceof int interface long native new package private protected public return short static strictfp super switch synchronized this throw throws transient try void volatile while true false null";
    KEYWORDS.split_ascii_whitespace().any(|k| k == name)
}

fn part(ch: char) -> bool {
    ch == '$' || unicode_ident::is_xid_continue(ch)
}

pub fn identifier_escapes(text: &str) -> impl Iterator<Item = (usize, &str, char)> {
    text.match_indices("\\u").filter_map(|(at, _)| {
        let rest = &text[at + 2..];
        let digits = rest.trim_start_matches('u');
        let hex = digits.get(..4)?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let ch = char::from_u32(u32::from_str_radix(hex, 16).ok()?)?;
        if !part(ch) {
            return None;
        }
        let end = text.len() - digits.len() + 4;
        Some((at, &text[at..end], ch))
    })
}

/// Decode individual identifier components, retaining original source for
/// lookups without escapes. This is not a string literal decoder.
pub fn java_identifier(text: &str) -> Cow<'_, str> {
    if !text.contains('\\') {
        return Cow::Borrowed(text);
    }
    let mut end = 0;
    let mut result = String::new();
    for (pos, raw, ch) in identifier_escapes(text) {
        result.push_str(&text[end..pos]);
        result.push(ch);
        end = pos + raw.len();
    }
    if end == 0 {
        return Cow::Borrowed(text);
    }
    result.push_str(&text[end..]);
    Cow::Owned(result)
}

pub(super) fn lexer_retry(
    source: &str,
    buffer: &mut Option<Vec<u8>>,
    skip: impl Fn(usize) -> bool,
) {
    if !source.contains("\\u") {
        return;
    }
    let mut processed = 0;
    for (pos, _) in source.match_indices("\\u") {
        if pos < processed {
            continue;
        }
        // Require the complete original token to decode as an identifier.
        // No whitespace, punctuation, malformed escapes, or new keywords.
        let boundary = |b: char| !part(b) && b != '\\';
        let begin = source[..pos].trim_end_matches(|ch| !boundary(ch)).len();
        let end = source[pos..]
            .find(boundary)
            .map_or(source.len(), |n| pos + n);
        processed = end;
        let word = &source[begin..end];
        if skip(pos) {
            continue;
        }
        let decoded = java_identifier(word);
        let mut letters = decoded.chars();
        if !letters
            .next()
            .is_some_and(|ch| matches!(ch, '_' | '$') || unicode_ident::is_xid_start(ch))
            || !letters.all(part)
            || java_keyword(&decoded)
        {
            continue;
        }
        let bytes = buffer.get_or_insert_with(|| source.as_bytes().to_vec());
        for (i, _) in word.match_indices('\\') {
            bytes[begin + i] = b'_';
        }
    }
}

fn decode(value: &mut String) {
    if let Cow::Owned(updated) = java_identifier(value) {
        *value = updated;
    }
}

fn expression(expr: &mut Expr) {
    match expr {
        Expr::Typed(ty) | Expr::EnclosingThis(ty) | Expr::QualifiedSuper(ty) => {
            if let Cow::Owned(s) = java_identifier(ty) {
                *ty = s.into()
            }
        }
        Expr::Operation(op) => {
            expression(&mut op.left);
            expression(&mut op.right);
        }
        _ => {}
    }
}

pub(super) fn normalize(unit: &mut Unit, budget: &Budget) -> Result<()> {
    decode(&mut unit.package);
    for site in &mut unit.doc_references {
        if let Cow::Owned(normalized) = java_identifier(&site.text) {
            site.text = normalized.into_boxed_str();
        }
    }
    for import in &mut unit.imports {
        decode(&mut import.path);
    }
    for (i, s) in unit.symbols.iter_mut().enumerate() {
        if i.is_multiple_of(256) {
            budget.check()?;
        }
        decode(&mut s.name);
        decode(&mut s.ty);
        for t in s.parents.iter_mut().chain(&mut s.type_params) {
            decode(t);
        }
        for p in &mut s.params {
            decode(&mut p.name);
            decode(&mut p.ty);
        }
        for attr in &mut s.annotations {
            decode(&mut attr.name);
        }
        expression(&mut s.value);
    }
    for (i, r) in unit.refs.iter_mut().enumerate() {
        if i.is_multiple_of(512) {
            budget.check()?;
        }
        if let Cow::Owned(name) = java_identifier(&r.name) {
            r.name = name.into();
        }
        expression(&mut r.receiver);
        for arg in &mut r.args {
            expression(arg);
        }
    }
    Ok(())
}
