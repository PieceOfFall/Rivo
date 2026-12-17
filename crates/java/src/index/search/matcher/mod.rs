//! Name matching for navigation only. Compile once per query, then derive
//! admission, word jumps and ordering from one set of disjoint matches.
mod compiled;
mod fragments;
mod initials;
mod layout;
mod score;
#[cfg(test)]
mod tests;
mod text;

use compiled::Compiled;
use fragments::Fragments;
use text::Text;
pub(super) use text::fold;

pub(super) struct Matcher {
    primary: Compiled,
    alternate: Option<Compiled>,
    initials: bool,
}

impl Matcher {
    pub(super) fn new(raw: &str) -> Self {
        Self {
            primary: Compiled::new(raw),
            alternate: layout::alternate(raw).map(|s| Compiled::new(&s)),
            initials: initials::accepts(raw),
        }
    }

    // Enhanced search also accepts Unicode case equivalents absent from
    // the platform's per-unit filter. Keep existing humps and exact hits.
    pub(super) fn find(&self, name: &str, enhanced: bool) -> Option<Found> {
        self.evaluate(name).or_else(|| {
            if !enhanced || name.is_ascii() {
                return None;
            }
            let canonical: String = name
                .chars()
                .map(|c| {
                    if c.is_ascii() {
                        return c;
                    }
                    let lower = fold(c);
                    if c.is_uppercase() {
                        icu_casemap::CaseMapper::new().simple_uppercase(lower)
                    } else {
                        lower
                    }
                })
                .collect();
            (canonical != name).then(|| self.evaluate(&canonical))?
        })
    }

    pub(super) fn evaluate(&self, name: &str) -> Option<Found> {
        let storage;
        let text = if name.is_ascii() {
            Text::Ascii(name.as_bytes())
        } else {
            storage = name.encode_utf16().collect::<Vec<_>>();
            Text::Unicode(&storage)
        };
        self.evaluate_text(&text).map(|(_, result)| result)
    }

    fn evaluate_text(&self, text: &Text<'_>) -> Option<(Fragments, Found)> {
        let hit = match (self.primary.find(text), self.alternate.as_ref()) {
            (None, Some(alt)) => alt.find(text).map(|m| (alt, m)),
            (Some(m), Some(alt)) if m.ranges().is_empty() => alt.find(text).map(|m| (alt, m)),
            (result, _) => result.map(|m| (&self.primary, m)),
        };
        if let Some((query, matched)) = hit {
            let degree = score::degree(&query.pattern, text, matched.ranges());
            let leading = matched.ranges().first().is_some_and(|r| r.start == 0);
            Some((matched, Found { degree, leading }))
        } else if self.initials {
            // Prefix preference only wraps the ordinary matcher. Pinyin
            // has its own bonuses, including for JavaBean accessors.
            let (matched, degree) = initials::find(&self.primary.pattern, text)?;
            Some((
                matched,
                Found {
                    degree,
                    leading: false,
                },
            ))
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Found {
    pub(super) degree: i32,
    pub(super) leading: bool,
}

const STAR: u16 = b'*' as u16;
const SPACE: u16 = b' ' as u16;
const DOT: u16 = b'.' as u16;

fn wildcard(c: u16) -> bool {
    matches!(c, STAR | SPACE)
}
