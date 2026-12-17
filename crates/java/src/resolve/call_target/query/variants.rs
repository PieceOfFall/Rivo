//! The three uses of a name in CallHierarchyAnalysisSupport have different
//! rules. In particular, member lookup may synthesize '#', comparison may
//! shorten an owner, and the second model search splits on a literal dot.
use std::borrow::Cow;

fn single_line(text: &str) -> Cow<'_, str> {
    let text = text.trim();
    if text.contains(['\r', '\n']) {
        Cow::Owned(text.replace(['\r', '\n'], " "))
    } else {
        Cow::Borrowed(text)
    }
}

pub(super) fn head(text: &str) -> &str {
    text.split_once('(').map_or(text, |(name, _)| name)
}

fn separator(text: &str) -> Option<usize> {
    let path = head(text);
    path.rfind('.').filter(|&p| p > 0 && p + 1 < path.len())
}

pub(super) fn callable(text: &str) -> Option<(&str, &str)> {
    if !text.contains('(') {
        return None;
    }
    let p = separator(text)?;
    Some((&text[..p], &head(text)[p + 1..]))
}

pub(super) fn lookup(text: &str) -> Vec<String> {
    let name = single_line(text);
    let mut ordered = Vec::<String>::with_capacity(6);
    let mut add = |variant: &str| {
        for spelling in [variant, head(variant)] {
            if !spelling.is_empty() && !ordered.iter().any(|item| item == spelling) {
                ordered.push(spelling.to_owned());
            }
        }
    };
    add(&name);
    if name.contains('#') {
        add(&name.replace('#', "."));
    }
    if let Some(p) = separator(&name) {
        add(&format!("{}#{}", &name[..p], &name[p + 1..]));
    }
    ordered
}

fn comparable(name: &str, parameterless: bool, mut test: impl FnMut(&str) -> bool) -> bool {
    let name = single_line(name);
    if name.is_empty() {
        return false;
    }
    let mut compare = |s: &str| test(s) || (parameterless && head(s) != s && test(head(s)));
    if compare(&name) {
        return true;
    }
    let dotted = if name.contains('#') {
        let spelling = name.replace('#', ".");
        if compare(&spelling) {
            return true;
        }
        Cow::Owned(spelling)
    } else {
        name
    };
    // Take a slice of the original dotted name. Package separators in
    // parameter types must never participate in owner shortening.
    let path = head(&dotted);
    if let Some(p) = path.rfind('.').filter(|&p| p > 0)
        && let Some(previous) = path[..p].rfind('.')
    {
        return compare(&dotted[previous + 1..]);
    }
    false
}

pub(super) struct Requested {
    names: Vec<String>,
    parameterless: bool,
}

impl Requested {
    pub(super) fn new(text: &str) -> Self {
        let parameterless = !text.contains('(');
        let mut names = Vec::with_capacity(3);
        comparable(text, parameterless, |s| {
            names.push(s.to_owned());
            false
        });
        Self {
            names,
            parameterless,
        }
    }

    pub(super) fn matches(&self, name: &str) -> bool {
        comparable(name, self.parameterless, |variant| {
            self.names.iter().any(|s| s == variant)
        })
    }
}
