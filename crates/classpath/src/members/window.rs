//! The class and symbol providers share a bounded result window. When it
//! fills, matching project constructors can remain visible even if no
//! method fits. Qualified lookups have an independent window.
use super::{Budget, Catalog, Location, Result, disk};
use crate::classfile;
use anyhow::ensure;
use rivo_java::{CallPattern, Snapshot};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};

const MAX_ENTRIES: usize = 4096;
const MAX_BYTES: usize = 48 << 20;

#[derive(Default)]
struct Shape {
    parents: Vec<String>,
    methods: Vec<(String, bool)>,
    fields: usize,
}

impl Shape {
    fn inherited(&self, signature: &str, classes: &HashMap<String, Shape>) -> bool {
        let mut seen = HashSet::new();
        let mut pending = self.parents.iter().collect::<Vec<_>>();
        while let Some(name) = pending.pop() {
            if seen.len() >= 128 {
                break;
            }
            if seen.insert(name)
                && let Some(base) = classes.get(name)
            {
                if base
                    .methods
                    .iter()
                    .any(|(params, virtual_method)| *virtual_method && params == signature)
                {
                    return true;
                }
                pending.extend(base.parents.iter());
            }
        }
        false
    }
}

/// Short names also participate in the second provider. Retain duplicates
/// from distinct classes without loading any of their declaration bodies.
#[derive(Clone)]
pub(crate) struct ArchiveWindow {
    types: Arc<[String]>,
    roots: usize,
}

impl ArchiveWindow {
    fn cacheable(&self) -> bool {
        self.types.iter().map(String::capacity).sum::<usize>() <= 32 * 1024
    }
}

#[derive(Default)]
pub(crate) struct MemberWindow {
    pub remaining: usize,
    pub types: Arc<[String]>,
}

impl Catalog {
    pub(crate) fn member_slots(
        &self,
        project: &Snapshot,
        member: &str,
        qualified: bool,
        budget: &Budget,
    ) -> Result<MemberWindow> {
        if member.is_empty() {
            return Ok(MemberWindow::default());
        }
        let pattern = CallPattern::new(member)?;
        let local = pattern.project_type_count(project, budget)?;
        if local >= CallPattern::LIMIT {
            return Ok(MemberWindow::default());
        }
        let cached = self.windows.lock().get(member).cloned();
        let window = if let Some(value) = cached {
            value
        } else {
            let window = self.window_counts(&pattern, budget)?;
            if member.len() <= 256 && window.cacheable() {
                let mut windows = self.windows.lock();
                if windows.len() >= 128 {
                    windows.clear();
                }
                windows.insert(member.to_owned(), window.clone());
            }
            window
        };
        let reserved = local + window.types.len() + if qualified { window.roots } else { 0 };
        Ok(MemberWindow {
            remaining: CallPattern::LIMIT.saturating_sub(reserved),
            types: window.types,
        })
    }

    fn window_counts(&self, pattern: &CallPattern<'_>, budget: &Budget) -> Result<ArchiveWindow> {
        let member = pattern.member();
        let mut entries = VecDeque::new();
        let mut types = Vec::new();
        let lower = member.to_lowercase();
        let incomplete = self.visit_tables(budget, None, |root, table, scan| {
            for (i, entry) in table.entries().enumerate() {
                if types.len() >= CallPattern::LIMIT {
                    return Ok(());
                }
                if i % 512 == 0 {
                    scan.check()?;
                }
                if disk::numbered(entry) {
                    continue;
                }
                let simple = entry
                    .trim_end_matches(".class")
                    .rsplit(['/', '$'])
                    .next()
                    .unwrap_or("");
                if pattern.rank_member(simple).is_some() {
                    types.push(simple.to_owned());
                }
            }
            table.search(&lower, scan, |entry, names| {
                if !disk::numbered(entry)
                    && entries.len() <= MAX_ENTRIES
                    && names.split('\t').any(|name| name == member)
                {
                    entries.push_back(Location {
                        root,
                        entry: entry.into(),
                    });
                }
            })
        })?;
        if types.len() >= CallPattern::LIMIT {
            return Ok(ArchiveWindow {
                types: types.into(),
                roots: 0,
            });
        }
        ensure!(
            !incomplete && entries.len() <= MAX_ENTRIES,
            "Incomplete short-name search for {member}"
        );
        let roots = self.count_roots(entries, member, budget)?;
        Ok(ArchiveWindow {
            types: types.into(),
            roots,
        })
    }

    /// A method can be inherited through an intermediate class which
    /// does not declare it. Read headers along those paths without
    /// decoding bodies or constructing the full SDK call graph.
    fn count_roots(
        &self,
        mut entries: VecDeque<Location>,
        member: &str,
        budget: &Budget,
    ) -> Result<usize> {
        let mut classes = HashMap::new();
        let mut queued: HashSet<_> = entries.iter().cloned().collect();
        let mut bytes = 0;
        while let Some(location) = entries.pop_front() {
            budget.check()?;
            ensure!(
                queued.len() <= MAX_ENTRIES,
                "Too many declarations for {member}"
            );
            let Some(data) = self.archives.optional(&location, budget)? else {
                continue;
            };
            bytes += data.len();
            ensure!(bytes <= MAX_BYTES, "Short-name declaration budget exceeded");
            let mut shape = Shape::default();
            let class = classfile::declarations(&data, |m| {
                if m.name != member || m.flags & 0x1000 != 0 {
                    return;
                }
                if let Some((params, _)) = m.descriptor.split_once(')') {
                    bytes += params.len();
                    if bytes <= MAX_BYTES {
                        shape
                            .methods
                            .push((params.into(), m.flags & (0x0002 | 0x0008) == 0));
                    }
                } else {
                    shape.fields += 1;
                }
            })?;
            ensure!(bytes <= MAX_BYTES, "Short-name declaration budget exceeded");
            let root = location.root;
            let Some(name) = disk::class_path(&location.entry, &self.archives.roots[root].kind)
            else {
                continue;
            };
            if class.name != name || classes.contains_key(name) {
                continue;
            }
            let prefix = &location.entry[..location.entry.len() - name.len() - ".class".len()];
            for parent in class.parents {
                bytes += parent.len();
                ensure!(
                    bytes <= MAX_BYTES && parent.len() <= 2048 && entries.len() < MAX_ENTRIES,
                    "Too many inherited declarations for {member}"
                );
                if !classes.contains_key(parent) {
                    let loc = Location {
                        root,
                        entry: format!("{prefix}{parent}.class"),
                    };
                    if queued.insert(loc.clone()) {
                        entries.push_back(loc);
                    }
                }
                shape.parents.push(parent.into());
            }
            classes.insert(name.to_owned(), shape);
        }
        let mut count = 0;
        for shape in classes.values() {
            budget.check()?;
            count += shape.fields;
            for (params, virtual_method) in &shape.methods {
                if !*virtual_method || !shape.inherited(params, &classes) {
                    count += 1;
                }
            }
            if count >= CallPattern::LIMIT {
                break;
            }
        }
        Ok(count)
    }
}
