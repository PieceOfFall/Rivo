use super::Policy;
use crate::Budget;
use anyhow::{Result, bail, ensure};

#[derive(Default)]
pub(super) struct Hunk<'a> {
    pub anchors: Vec<&'a str>,
    pub old: Vec<&'a str>,
    pub new: Vec<&'a str>,
    pub eof: bool,
    pub position: Option<Position>,
}

pub(super) struct Position {
    pub at: usize,
    pub old_terminated: bool,
    pub new_terminated: bool,
}

impl<'a> Hunk<'a> {
    pub fn add_row(&mut self, line: &'a str) -> Result<()> {
        match line.as_bytes().first() {
            Some(b' ') | None => {
                let shared = line.get(1..).unwrap_or_default();
                self.old.push(shared);
                self.new.push(shared);
            }
            Some(b'-') => self.old.push(&line[1..]),
            Some(b'+') => self.new.push(&line[1..]),
            _ => bail!("Invalid patch line prefix"),
        }
        Ok(())
    }

    /// Prefer an exact match. IDEA also accepts indentation differences.
    /// Whichever level succeeds must select a unique range.
    fn locate(
        &self,
        rows: &[&str],
        cursor: usize,
        policy: Policy,
        budget: &Budget,
    ) -> Result<Option<usize>> {
        if let Some(pos) = &self.position
            && (policy == Policy::Checked || self.old.is_empty())
        {
            let end = pos
                .at
                .checked_add(self.old.len())
                .filter(|&n| n <= rows.len());
            return Ok(end.filter(|&n| rows[pos.at..n] == self.old).map(|_| pos.at));
        }
        if self.old.is_empty() {
            return Ok(Some(if cursor == 0 || self.eof {
                rows.len()
            } else {
                cursor
            }));
        }
        let modes: &[fn(&str) -> &str] = if policy == Policy::Idea {
            &[|s| s, str::trim_end, str::trim]
        } else {
            &[|s| s]
        };
        if self.old.len() > rows.len() - cursor {
            return Ok(None);
        }
        for normalize in modes {
            if self.eof {
                let at = rows.len() - self.old.len();
                if rows[at..]
                    .iter()
                    .zip(&self.old)
                    .all(|(a, b)| normalize(a) == normalize(b))
                {
                    return Ok(Some(at));
                }
            } else if let Some(at) = unique_match(&rows[cursor..], &self.old, *normalize, budget)? {
                return Ok(Some(cursor + at));
            }
        }
        Ok(None)
    }
}

/// Knuth–Morris–Pratt over complete lines. A repeated generated section can
/// otherwise require comparing every line of a long hunk at every offset.
/// Keep the prefix after a match so overlapping occurrences count too.
fn unique_match(
    rows: &[&str],
    old: &[&str],
    normalize: fn(&str) -> &str,
    budget: &Budget,
) -> Result<Option<usize>> {
    let words = old.iter().copied().map(normalize).collect::<Vec<_>>();
    let mut prefix = vec![0; words.len()];
    let advance = |mut k: usize, word: &str, table: &[usize]| {
        while k > 0 && words[k] != word {
            k = table[k - 1];
        }
        k + usize::from(words[k] == word)
    };
    for i in 1..words.len() {
        if i % 1024 == 0 {
            budget.check()?;
        }
        prefix[i] = advance(prefix[i - 1], words[i], &prefix);
    }
    let mut found = None;
    let mut count = 0;
    for (index, row) in rows.iter().enumerate() {
        if index % 1024 == 0 {
            budget.check()?;
        }
        count = advance(count, normalize(row), &prefix);
        if count == words.len() {
            ensure!(
                found.is_none(),
                "Ambiguous patch context. Include more context"
            );
            found = Some(index + 1 - count);
            count = prefix[count - 1];
        }
    }
    Ok(found)
}

/// Return None for a stale match without publishing earlier hunks from the
/// same operation. Preserve the input's line separators and terminal newline.
pub(super) fn apply<'a>(
    before: &'a str,
    hunks: &[Hunk<'a>],
    policy: Policy,
    budget: &Budget,
) -> Result<Option<String>> {
    let eol = if before.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut trailing = before.is_empty() || before.ends_with('\n');
    let mut rows = Vec::new();
    for row in before.lines() {
        ensure!(rows.len() < 2_000_000, "Too many lines to patch");
        rows.push(row);
    }
    let mut cursor = 0;
    for hunk in hunks {
        budget.check()?;
        for anchor in &hunk.anchors {
            let Some(offset) = rows[cursor..].iter().position(|s| s.trim() == *anchor) else {
                return Ok(None);
            };
            cursor += offset + 1;
        }
        let Some(start) = hunk.locate(&rows, cursor, policy, budget)? else {
            return Ok(None);
        };
        let end = start + hunk.old.len();
        if let Some(pos) = &hunk.position
            && end == rows.len()
        {
            if !hunk.old.is_empty() && trailing != pos.old_terminated {
                return Ok(None);
            }
            trailing = pos.new_terminated;
        }
        rows.splice(start..end, hunk.new.iter().copied());
        cursor = start + hunk.new.len();
    }
    let mut result = rows.join(eol);
    if trailing && !rows.is_empty() {
        result.push_str(eol)
    }
    Ok(Some(result))
}
