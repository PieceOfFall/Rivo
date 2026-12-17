//! Lowercase pinyin initials are a fallback for contiguous Han characters.
//! Keep every reading of a polyphone and never join through Latin text.
use super::{Fragments, STAR, Text, text::scalar};
use pinyin::ToPinyinMulti;

pub(super) fn accepts(raw: &str) -> bool {
    let q = raw.strip_prefix('*').unwrap_or(raw);
    !q.is_empty()
        && q.bytes()
            .all(|b| b.is_ascii_lowercase() && !matches!(b, b'i' | b'u' | b'v'))
}

pub(super) fn find(pattern: &[u16], name: &Text<'_>) -> Option<(Fragments, i32)> {
    let Text::Unicode(chars) = name else {
        return None;
    };
    let query = pattern.strip_prefix(&[STAR]).unwrap_or(pattern);
    if query.len() > chars.len() {
        return None;
    }
    let mut left = 64 * 1024 + chars.len();
    'next: for (start, group) in chars.windows(query.len()).enumerate() {
        for (c, wanted) in group.iter().zip(query) {
            left = left.checked_sub(1)?;
            let c = scalar(*c);
            if !matches!(c, '\u{3400}'..='\u{9fff}')
                || !c.to_pinyin_multi().is_some_and(|readings| {
                    readings
                        .into_iter()
                        .any(|reading| reading.first_letter().starts_with(scalar(*wanted)))
                })
            {
                continue 'next;
            }
        }
        let bonus = if start == 0 {
            500
        } else if ["is", "get", "set"]
            .iter()
            .any(|s| chars[..start].iter().copied().eq(s.encode_utf16()))
        {
            200
        } else {
            0
        };
        return Some((
            Fragments::single(start..start + query.len()),
            bonus + query.len() as i32,
        ));
    }
    None
}
