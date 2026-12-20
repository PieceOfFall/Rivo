//! A constant field can erase invocations from an otherwise compiled class.
//! Keep only a short list of suspect source units per JVM method name. The
//! Java resolver checks every selected file before it can contribute an edge.
pub(super) mod guards;
use super::{HashMap, HashSet, Location, Session};
use anyhow::{Result, ensure};
use rivo_core::Budget;

pub(super) const MAX_BYTES: usize = 32 << 20;
pub(super) const MAX_NAMES: usize = 256 * 1024;

pub(super) fn files<'a>(
    session: &'a Session,
    extra: impl Iterator<Item = &'a Location>,
    budget: &Budget,
) -> Result<Vec<Location>> {
    let graph = &session.data.graph;
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    // A visible constant can be inlined into source files of indirect
    // subclasses, even when the declaring class has no source attachment.
    let mut inherited = HashSet::new();
    let mut pending = graph
        .classes
        .iter()
        .filter(|c| c.shared_predicate)
        .map(|c| c.name)
        .collect::<Vec<_>>();
    while let Some(owner) = pending.pop() {
        budget.check()?;
        if inherited.insert(owner) {
            pending.extend(graph.subclasses(owner));
        }
    }
    for class in &graph.classes {
        if (class.constant_predicate || inherited.contains(&class.name))
            && let Some(loc) = session.source(class.name)
            && seen.insert(loc)
        {
            files.push(loc.clone());
        }
    }
    ensure!(
        files.len() <= super::MAX_FILES,
        "Too many conditional SDK sources"
    );
    for loc in extra {
        if files.len() == super::MAX_FILES {
            break;
        }
        if seen.insert(loc) {
            files.push(loc.clone());
        }
    }
    Ok(files)
}

pub(super) fn select(
    session: &Session,
    files: &[Location],
    budget: &Budget,
) -> Result<HashMap<u32, Vec<usize>>> {
    let graph = &session.data.graph;
    let mut out = HashMap::<u32, Vec<usize>>::new();
    let locations = files
        .iter()
        .enumerate()
        .map(|(i, loc)| (loc, i))
        .collect::<HashMap<_, _>>();
    if locations.is_empty() {
        return Ok(out);
    }
    let mut counts = HashMap::<(usize, u32), usize>::new();
    let mut bytes = 0;
    for (file, loc) in files.iter().enumerate() {
        let data = session.catalog.archives.content(loc, budget)?;
        bytes += data.len();
        ensure!(bytes <= MAX_BYTES, "Conditional SDK source limit exceeded");
        let Ok(text) = std::str::from_utf8(&data) else {
            continue;
        };
        // An overestimate (e.g. comments, strings) costs a parse but
        // cannot introduce a caller. Do not retain raw source text.
        for (n, at) in memchr::memchr_iter(b'(', &data).enumerate() {
            if n % 1024 == 0 {
                budget.check()?;
            }
            let prefix = text[..at].trim_end();
            let start = prefix
                .trim_end_matches(|c: char| c.is_alphanumeric() || matches!(c, '$' | '_'))
                .len();
            if start < prefix.len()
                && let Some(name) = graph.id(&prefix[start..])
            {
                *counts.entry((file, name)).or_default() += 1;
                ensure!(
                    counts.len() <= MAX_NAMES,
                    "Conditional SDK name limit exceeded"
                );
            }
        }
    }
    // Count all siblings, including anonymous and nested owners with
    // the same SourceFile. Suppress names fully covered by bytecode.
    let mut owners = HashMap::new();
    for (i, class) in graph.classes.iter().enumerate() {
        if i % 1024 == 0 {
            budget.check()?;
        }
        if let Some(loc) = session.source(class.name)
            && let Some(&file) = locations.get(loc)
        {
            owners.insert(class.name, file);
        }
    }
    let mut covered = |file: usize, name| {
        if let Some(n) = counts.get_mut(&(file, name)) {
            *n = n.saturating_sub(1);
        }
    };
    let mut callers = Vec::with_capacity(graph.methods.len());
    for (i, method) in graph.methods.iter().enumerate() {
        if i % 8192 == 0 {
            budget.check()?;
        }
        let file = owners.get(&method.owner).copied().unwrap_or(usize::MAX);
        callers.push(file);
        if file != usize::MAX {
            covered(file, method.name);
        }
    }
    for (i, call) in graph.calls.iter().enumerate() {
        if i % 8192 == 0 {
            budget.check()?;
        }
        let file = callers[call.caller as usize];
        if file != usize::MAX {
            covered(file, call.name());
        }
    }
    for ((file, name), count) in counts {
        if count != 0 && !graph.methods_named(name).is_empty() {
            out.entry(name).or_default().push(file);
        }
    }
    for list in out.values_mut() {
        list.sort_unstable();
    }
    Ok(out)
}
