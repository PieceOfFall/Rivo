//! A broad short-name query can match more owners than there are slots.
//! Rank the compiled declarations and connect their parents first. A full
//! source unit is only needed to display one of the surviving alternatives
//! or to visit the selected root.

use super::{
    CallPattern, Location, Lookup, MAX_READ, Result, Snapshot, Source, SymbolId, labels::Labels,
};
use crate::{
    declarations::{MAX_BYTES, MAX_ENTRY, MAX_SYMBOLS, binary, relative},
    members::{CallMatches, MemberWindow},
};
use anyhow::ensure;
use rivo_java::Resolver;
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

const MAX_CLASSES: usize = 4096;
impl Lookup<'_> {
    pub(super) fn select(
        &self,
        project: Arc<Snapshot>,
        pattern: &CallPattern<'_>,
        matches: &CallMatches,
        window: &MemberWindow,
    ) -> Result<(Arc<Snapshot>, SymbolId)> {
        ensure!(
            !matches.incomplete,
            "Incomplete library member index. Pass one exact signature as symbolFqn."
        );
        let scope = self.index(&project, pattern, matches)?;
        let known = |name: &str| self.catalog.get(name).is_some();
        let resolver = Resolver::new(&scope).with_type_catalog(&known);
        let mut labels = Labels::compact();
        let project_file_count = project.files.len() as u32;
        let id = self.query.select_unqualified(
            &resolver,
            pattern,
            self.budget,
            window.remaining,
            &window.types,
            |id| {
                if id.file < project_file_count
                    || scope
                        .unit(id.file)
                        .binary_method(id.local)
                        .is_some_and(|m| m.source.is_some())
                {
                    return Ok(None);
                }
                Ok(labels
                    .declaration(self, &scope, id)?
                    .map(|(file, method)| file.call_label(method)))
            },
        )?;
        self.finish(project, &scope, id, &mut labels)
    }

    fn index(
        &self,
        project: &Snapshot,
        pattern: &CallPattern<'_>,
        matches: &CallMatches,
    ) -> Result<Snapshot> {
        let mut files = Vec::new();
        let mut queued = HashSet::new();
        let mut pending = VecDeque::new();
        for owner in &matches.owners {
            self.budget.check()?;
            if project.types_named(&owner.name).is_empty() && queued.insert(owner.name.clone()) {
                pending.push_back((owner.name.clone(), owner.binary.clone()));
            }
        }
        let archives = &self.catalog.archives;
        let mut bytes = 0;
        let mut symbols = 0;
        let mut retained = 0usize;
        let mut seen = HashSet::new();
        while let Some((name, binary)) = pending.pop_front() {
            self.budget.check()?;
            let loc = binary.or_else(|| {
                let source = self.catalog.location(&name)?;
                self.catalog.indexed_binary(&name, &source).or(Some(source))
            });
            let Some(loc) = loc else { continue };
            if !seen.insert(loc.clone()) {
                continue;
            }
            let mut source = if loc.binary() {
                let Some(data) = archives.optional(&loc, self.budget)? else {
                    continue;
                };
                let len = data.len() as u64;
                ensure!(
                    len <= MAX_ENTRY && bytes + len <= MAX_READ,
                    "Call hierarchy signature read limit exceeded"
                );
                let unit = binary::call_index(&name, &data, self.budget, pattern)?;
                let path = format!(
                    "{}!/{}",
                    relative(self.project.root(), &archives.roots[loc.root].path),
                    loc.entry
                );
                Source {
                    unit: Arc::new(unit),
                    bytes: len,
                    path,
                }
            } else {
                let Some(source) = archives.declaration(self.project, &name, loc, self.budget)?
                else {
                    continue;
                };
                source
            };
            self.catalog
                .bind_mirror(self.project, &name, &mut source, &mut bytes, self.budget)?;
            bytes += source.bytes;
            symbols += source.unit.symbols.len();
            // Charge projected declarations separately from streamed
            // archive bytes. The serializer counts variable-length data
            // without allocating a second copy of the index.
            retained += size_of::<rivo_syntax::Unit>()
                + source.path.len()
                + source.unit.binary_source.as_deref().map_or(0, str::len)
                + std::mem::size_of_val(source.unit.symbols.as_slice())
                + postcard::experimental::serialized_size(source.unit.as_ref())?
                + std::mem::size_of_val(source.unit.binary_methods.as_slice())
                + source
                    .unit
                    .binary_methods
                    .iter()
                    .map(|m| m.descriptor.len() + m.inferred.len())
                    .sum::<usize>();
            ensure!(
                bytes <= MAX_READ && symbols <= MAX_SYMBOLS && retained as u64 <= MAX_BYTES,
                "Call hierarchy declaration limit exceeded"
            );
            for ty in source.unit.symbols.iter().filter(|s| s.kind.is_type()) {
                for supertype in &ty.parents {
                    let parent = supertype.split('<').next().unwrap_or(supertype);
                    if parent != "java.lang.Object"
                        && project.types_named(parent).is_empty()
                        && queued.insert(parent.to_string())
                    {
                        ensure!(
                            queued.len() <= MAX_CLASSES,
                            "Call hierarchy owner limit exceeded"
                        );
                        pending.push_back((parent.to_owned(), None::<Location>));
                    }
                }
            }
            files.push(source);
        }
        project.with_declarations_at(files, self.catalog.sdk_release, self.budget)
    }
}
