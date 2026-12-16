//! Render annotations at the JVM type_path location in a canonical Java
//! signature. A path that cannot be represented stays off the outer type.
use super::Attributes;
use std::collections::BTreeMap;

// Return the offset of the nth argument in this type and its exclusive end.
fn argument(ty: &str, index: u8) -> Option<(usize, usize)> {
    let open = ty.find('<')?;
    let mut depth = 0usize;
    let mut start = open + 1;
    let mut i = 0usize;
    for (offset, c) in ty.char_indices().skip_while(|&(n, _)| n <= open) {
        match c {
            ',' | '>' if depth == 0 => {
                if i == index as usize {
                    return Some((start, offset));
                }
                if c == '>' {
                    return None;
                }
                start = offset + 1;
                i += 1;
            }
            '<' => depth += 1,
            '>' => depth -= 1,
            _ => {}
        }
    }
    None
}

// JVMS 4.7.20.2. Each pair walks to an array component, an inner type,
// a wildcard bound or an indexed type argument. Dimensions follow the
// leaf name in source, even though the outermost array is the path root.
fn site(mut ty: &str, path: &[u8]) -> Option<(usize, bool)> {
    let mut start = 0usize;
    let mut dimension = 0usize;
    let mut inner = 0usize;
    for &step in path.as_chunks::<2>().0 {
        match step {
            [0, 0] => dimension += 1,
            [1, 0] => inner += 1,
            [2, 0] => {
                let bound = ty
                    .strip_prefix("? extends ")
                    .or_else(|| ty.strip_prefix("? super "))?;
                start += ty.len() - bound.len();
                ty = bound;
                dimension = 0;
                inner = 0;
            }
            [3, index] => {
                let (from, to) = argument(ty, index)?;
                ty = &ty[from..to];
                start += from;
                dimension = 0;
                inner = 0;
            }
            _ => return None,
        }
    }
    if ty.starts_with('?') {
        return Some((start, false));
    }
    let stem = ty.strip_suffix("...").unwrap_or(ty);
    let leaf = stem.trim_end_matches("[]");
    let dimensions = (stem.len() - leaf.len()) / 2 + usize::from(ty.len() != stem.len());
    if dimension < dimensions {
        return Some((start + leaf.len() + 2 * dimension, true));
    }
    if dimension != dimensions || leaf.is_empty() {
        return None;
    }
    let name = leaf.split('<').next()?;
    let last = name.rfind('.').map_or(0, |i| i + 1);
    let type_start = name
        .split('.')
        .scan(0, |offset, segment| {
            let n = *offset;
            *offset += segment.len() + 1;
            Some((n, segment))
        })
        .skip_while(|(_, s)| !s.starts_with(char::is_uppercase))
        .nth(inner);
    let offset = type_start.map_or(last, |(n, _)| n);
    Some((start + offset, false))
}

pub(super) fn render(attrs: &Attributes<'_>, parameter: Option<u8>, raw: &str) -> String {
    let ty = raw.replace(", ", ",");
    let mut insertions = BTreeMap::<usize, String>::new();
    let mut work = 0usize;
    for (target, attr) in &attrs.items {
        if target.parameter != parameter {
            continue;
        }
        if let Some(path) = target.path {
            work += ty.len() * (1 + path.len() / 2);
            if work > 8 << 20 {
                break;
            }
            if let Some((at, space)) = site(&ty, path) {
                let part = insertions.entry(at).or_default();
                if space && part.is_empty() {
                    part.push(' ')
                }
                part.push_str(&attr.java());
                part.push(' ');
            }
        } else if parameter.is_some() {
            let prefix = insertions.entry(0).or_default();
            prefix.push_str(&attr.java());
            prefix.push(' ');
        }
    }
    if insertions.is_empty() {
        return ty;
    }
    let mut result = String::new();
    let mut from = 0;
    for (index, part) in insertions {
        result += &ty[from..index];
        result += &part;
        from = index;
    }
    result + &ty[from..]
}
