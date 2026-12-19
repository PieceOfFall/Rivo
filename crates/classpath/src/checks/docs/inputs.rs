//! Collect just the additional declarations needed to resolve one file's
//! documentation. Source sets are checked separately after binding.
use super::{CheckClasspath, platform, qualified, references, type_name};
use crate::{
    catalog::Catalog,
    declarations::{MAX_BYTES, MAX_CLASSES, MAX_SYMBOLS, View},
};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{Resolver, Snapshot, Source, SymbolId};
use rivo_syntax::Kind;
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

/// Gather the requested classes and their super types once per inspected
/// file. Class paths prefer the ordered compile roots, with allScope used
/// only on a miss. A paired source archive never supersedes compiled flags.
#[derive(Default)]
pub(super) struct Inputs {
    seen: HashSet<String>,
    pending: VecDeque<String>,
    pub(super) sources: Vec<Source>,
    pub(super) hidden: HashSet<String>,
    pub(super) unavailable: HashSet<String>,
    bytes: u64,
    symbols: usize,
    pub(super) limited: bool,
}

impl Inputs {
    pub(super) fn gather(
        cp: &CheckClasspath,
        project: &Project,
        source: &Snapshot,
        file: u32,
        text: &str,
        budget: &Budget,
    ) -> Result<(Self, Option<Arc<Catalog>>)> {
        let unit = source.unit(file);
        let mut inputs = Inputs::default();
        let mut parents = HashSet::new();
        let mut external = Vec::new();
        let mut values = false;
        let r = Resolver::new(source);
        for (site, target) in references(unit, text) {
            budget.check()?;
            let link = target.link;
            values |= target.tag == "value";
            let qualifier = type_name(link.qualifier);
            let member = link
                .member
                .or_else(|| (!qualifier.contains('.')).then_some(qualifier));
            for (name, with_member) in std::iter::once((qualifier, link.member.is_some())).chain(
                target
                    .component_types()
                    .map(|(_, param)| (type_name(param), false)),
            ) {
                if let Some(class) = r.doc_class(file, site.context, name) {
                    if with_member && parents.insert(class) {
                        inputs.parents(&r, class, budget)?;
                        match r.db.symbol(class).kind {
                            Kind::Enum => inputs.enqueue("java.lang.Enum"),
                            Kind::Record => inputs.enqueue("java.lang.Record"),
                            _ => (),
                        }
                    }
                    continue;
                }
                if name == "super"
                    && let Some(class) = r.doc_class(file, site.context, "")
                {
                    inputs.parents(&r, class, budget)?;
                    inputs.enqueue(r.doc_implicit_super(class));
                }
                if name.is_empty()
                    || rivo_syntax::java_keyword(name)
                    || r.doc_type_parameter(file, site.context, name)
                {
                    continue;
                }
                let key = qualified(&r, file, site.context, name);
                if !with_member && rivo_java_se::is_platform_type(&key) {
                    continue;
                }
                external.push((site.context, name));
            }
            // An implicit superclass is absent from the syntax model.
            // Look up the declaration only for names Object contributes.
            if let Some(member) = member
                && let Some(class) = r.doc_class(
                    file,
                    site.context,
                    if link.member.is_none() { "" } else { qualifier },
                )
                && !matches!(r.db.symbol(class).kind, Kind::Interface | Kind::Annotation)
                && rivo_java_se::generics::class_for_inheritance(
                    "java.lang.Object",
                    source.release(file),
                )
                .is_some_and(|base| base.super_methods(member).next().is_some())
            {
                inputs.enqueue("java.lang.Object");
            }
        }
        let mut catalog = None;
        if values || !inputs.pending.is_empty() || !external.is_empty() {
            let index = cp.libraries.index(project, budget)?;
            let active = cp.active();
            let known = |key: &str| {
                active.is_some_and(|i| i.locate(key).is_some()) || index.get(key).is_some()
            };
            let all = Resolver::new(source).with_type_catalog(&known);
            for (context, name) in external {
                budget.check()?;
                inputs.enqueue(&qualified(&all, file, context, name));
            }
            inputs.load(project, cp, &index, source, budget)?;
            catalog = Some(index);
        }
        Ok((inputs, catalog))
    }

    fn enqueue(&mut self, name: &str) {
        if self.seen.contains(name) || name.is_empty() {
            return;
        }
        if self.seen.len() >= MAX_CLASSES || name.len() > 2048 {
            self.limited = true;
            return;
        }
        self.seen.insert(name.to_owned());
        self.pending.push_back(name.to_owned());
    }

    fn parents(&mut self, r: &Resolver<'_>, class: SymbolId, budget: &Budget) -> Result<()> {
        let mut pending = vec![class];
        let mut visited = HashSet::new();
        while let Some(owner) = pending.pop() {
            budget.check()?;
            if !visited.insert(owner) {
                continue;
            }
            if visited.len() > MAX_CLASSES {
                self.limited = true;
                break;
            }
            for (name, id) in r.direct_super_types(owner) {
                if let Some(id) = id {
                    pending.push(id);
                } else {
                    self.enqueue(&platform(&name).unwrap_or(name));
                }
            }
        }
        Ok(())
    }

    fn load(
        &mut self,
        project: &Project,
        cp: &CheckClasspath,
        catalog: &Catalog,
        source: &Snapshot,
        budget: &Budget,
    ) -> Result<()> {
        while let Some(name) = self.pending.pop_front() {
            budget.check()?;
            if !source.types_named(&name).is_empty() {
                continue;
            }
            let (archives, location, visible) = if let Some(index) = cp.active()
                && let Some(loc) = index.locate(&name)
            {
                (&index.archives, loc, true)
            } else {
                let mut key = name.as_str();
                let loc = loop {
                    if let Some(loc) = catalog.get(key) {
                        break Some(loc);
                    }
                    let Some((outer, _)) = key.rsplit_once('.') else {
                        break None;
                    };
                    key = outer;
                };
                let Some(loc) = loc else { continue };
                let binary = catalog.indexed_binary(&name, loc);
                let Some(decl) = binary.or_else(|| (key == name).then(|| loc.clone())) else {
                    continue;
                };
                // An SDK source entry names the outer class. indexed_binary
                // can derive a path for any suffix, including a nonexistent
                // nested type. Check the directory before loading the ABI.
                if key != name && !catalog.archives.contains(&decl, budget)? {
                    continue;
                }
                let visible = catalog.archives.roots[decl.root].sdk();
                (&catalog.archives, decl, visible)
            };
            let Some(decl) =
                archives.declaration_in(project, &name, location, View::Documentation, budget)?
            else {
                self.unavailable.insert(name);
                continue;
            };
            self.bytes += decl.bytes;
            self.symbols += decl.unit.symbols.len();
            if self.bytes > MAX_BYTES || self.symbols > MAX_SYMBOLS {
                self.limited = true;
                break;
            }
            if !visible {
                self.hidden.insert(decl.path.clone());
            }
            if decl.unit.binary_version.is_some() {
                if let Some(primary) = &decl.unit.binary_source
                    && primary.rsplit_once('.').map_or("", |(pkg, _)| pkg) != decl.unit.package
                {
                    self.enqueue(&decl.unit.package);
                }
                if let Some(class) = decl.unit.symbols.first() {
                    for parent in &class.parents {
                        self.enqueue(parent.split('<').next().unwrap_or(parent));
                    }
                }
            }
            self.sources.push(decl);
        }
        Ok(())
    }
}
