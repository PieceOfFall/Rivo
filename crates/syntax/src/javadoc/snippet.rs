//! The snippet header belongs to the doc tag. Only the content following
//! its colon is part of the injected language.
use super::InlineTag;

fn trim_prefix(text: &str) -> &str {
    text.trim_start_matches(|c: char| c.is_whitespace() || c == '*')
}

pub struct Snippet<'a> {
    rest: &'a str,
    end: usize,
}

impl<'a> InlineTag<'a> {
    pub fn snippet(self) -> Snippet<'a> {
        Snippet {
            rest: trim_prefix(self.body),
            end: self.value_start() + self.body.len(),
        }
    }
}

impl<'a> Snippet<'a> {
    /// Name, unquoted value, and offset of the value including an optional
    /// opening quote. File diagnostics need the offset in the original text.
    pub fn attribute(&mut self) -> Option<(&'a str, &'a str, usize)> {
        while !self.rest.is_empty() && !self.rest.starts_with(':') {
            let key = self
                .rest
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .next()?;
            if key.is_empty() {
                return None;
            }
            self.rest = trim_prefix(&self.rest[key.len()..]);
            let Some(after) = self.rest.strip_prefix('=') else {
                continue;
            };
            self.rest = trim_prefix(after);
            let at = self.end - self.rest.len();
            let value = if let Some(quote @ ('\'' | '"')) = self.rest.chars().next() {
                let (value, tail) = self.rest[1..].split_once(quote)?;
                self.rest = trim_prefix(tail);
                value
            } else {
                let len = self
                    .rest
                    .find(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '$')
                    .unwrap_or(self.rest.len());
                if len == 0 {
                    return None;
                }
                let value = &self.rest[..len];
                self.rest = trim_prefix(&self.rest[len..]);
                value
            };
            return Some((key, value, at));
        }
        None
    }

    pub fn java_body(mut self) -> Option<(usize, &'a str)> {
        while let Some((key, value, _)) = self.attribute() {
            if key == "lang" && !value.eq_ignore_ascii_case("java") {
                return None;
            }
        }
        self.body()
    }

    pub fn body(mut self) -> Option<(usize, &'a str)> {
        while self.attribute().is_some() {}
        let body = self.rest.strip_prefix(':')?;
        Some((self.end - body.len(), body))
    }
}

/// Resolve both inspection and quick-documentation file references inside the host directory.
pub fn snippet_file(
    project: &rivo_core::Project,
    file: &str,
    relative: &str,
    by_class: bool,
    budget: &rivo_core::Budget,
) -> anyhow::Result<Option<std::path::PathBuf>> {
    budget.check()?;
    // Interpret segments as children of snippet-files, including on Windows.
    if relative.len() > 4096
        || relative.contains(['\\', ':', '\0'])
        || relative
            .split('/')
            .any(|piece| matches!(piece, "" | "." | ".."))
    {
        return Ok(None);
    }
    let Some(parent) = std::path::Path::new(file).parent() else {
        return Ok(None);
    };
    let path = parent.join("snippet-files").join(relative);
    if project.require_file(&path).is_ok() {
        return Ok(Some(path));
    }
    if by_class && let Some(dir) = path.parent() {
        // Class references permit a case-insensitive extension, while an
        // explicit file reference uses the file system's name comparison.
        if let Ok(siblings) = project.direct_files(dir, budget) {
            return Ok(siblings.into_iter().find(|other| {
                other.file_stem() == path.file_stem()
                    && other
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("java"))
            }));
        }
        budget.check()?;
    }
    Ok(None)
}

/// PsiSnippetDocTagImpl.getContentRanges computes a common offset in
/// the original comment *before* removing each line's leading star.
/// The line following the colon can start in the middle of a host line.
pub(super) fn injected_text(body: &str) -> String {
    fn prefix(line: &str) -> (usize, bool) {
        let text = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
        let content = text
            .trim_start_matches('*')
            .trim_start_matches(|c: char| c.is_ascii_whitespace());
        let blank = content.is_empty();
        let offset = if blank {
            line.len()
        } else if let Some(rest) = text.strip_prefix('*') {
            line.len()
                - rest
                    .trim_start_matches(|c: char| c.is_ascii_whitespace())
                    .len()
        } else {
            0
        };
        (offset, blank)
    }
    let mut start = None;
    let mut end = 0;
    let mut indent = usize::MAX;
    let mut current = usize::MAX;
    for (i, line) in body.lines().enumerate() {
        let (offset, blank) = prefix(line);
        if start.is_none() && blank {
            continue;
        }
        current = current.min(offset);
        if !blank {
            start.get_or_insert(i);
            end = i;
            indent = current;
        }
    }
    let Some(first) = start else {
        return String::new();
    };
    let mut text = String::new();
    for (i, line) in body.lines().enumerate().take(end + 1).skip(first) {
        if i > first {
            text.push('\n');
        }
        let stars = line.len() - line.trim_start_matches([' ', '*']).len();
        let marker = line[..stars].rfind('*').map_or(0, |p| p + 1);
        text.push_str(&line[indent.max(marker)..]);
    }
    text
}
