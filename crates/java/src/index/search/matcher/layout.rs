//! On Linux a headless IDE can still recognize standard Russian key
//! positions. A query containing ASCII letters is never reinterpreted.
use super::text::letter;

pub(super) fn alternate(raw: &str) -> Option<String> {
    if raw.is_ascii()
        || raw.bytes().any(|c| c.is_ascii_alphabetic())
        || !raw.chars().any(|c| c.len_utf16() == 1 && letter(c))
    {
        return None;
    }
    // Physical rows from the Russian ЙЦУКЕН and US QWERTY layouts.
    const ROWS: [(&str, &[u8]); 3] = [
        ("йцукенгшщзхъ", b"qwertyuiop[]"),
        ("фывапролджэ", b"asdfghjkl;'"),
        ("ячсмитьбю.", b"zxcvbnm,./"),
    ];
    let mut changed = false;
    let mapped = raw
        .chars()
        .map(|c| {
            let key = c.to_lowercase().next().unwrap_or(c);
            for (keys, row) in ROWS {
                if let Some(i) = keys.chars().position(|k| k == key) {
                    changed = true;
                    let ascii = char::from(row[i]);
                    return if key == c {
                        ascii
                    } else {
                        ascii.to_ascii_uppercase()
                    };
                }
            }
            c
        })
        .collect();
    changed.then_some(mapped)
}
