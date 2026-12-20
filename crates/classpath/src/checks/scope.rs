//! Add only the ABI needed by this file. No library references, source
//! attachments or unrelated overloads enter the persistent project index.
mod outgoing;
use super::index::Index;
use crate::{
    archive::Location,
    declarations::{MAX_BYTES, MAX_CLASSES, MAX_SYMBOLS, View},
};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{RefId, Resolver, Snapshot, SymbolId};
use rivo_syntax::{Expr, Kind, Unit, UseKind};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

const MAX_LOOKUPS: usize = 65_536;

struct Needed<'a> {
    index: &'a Index,
    db: &'a Snapshot,
    seen: HashSet<String>,
    pending: VecDeque<(String, Location)>,
    lookups: usize,
}

impl<'a> Needed<'a> {
    fn full(&self) -> bool {
        self.seen.len() >= MAX_CLASSES || self.lookups >= MAX_LOOKUPS
    }

    fn include(&mut self, name: &str) {
        if self.full() || name.len() > 2048 || name.starts_with("java.") {
            return;
        }
        self.lookups += 1;
        if let Some(loc) = self.index.locate(name)
            && self.db.types_named(name).is_empty()
            && !rivo_java_se::is_platform_type(name)
            && self.seen.insert(name.into())
        {
            self.pending.push_back((name.into(), loc));
        }
    }

    // Ancestors in other project files can inherit from binaries absent
    // from the leaf's import list. Resolve only those edges, without loading
    // all the unrelated declarations used by each ancestor file.
    fn super_types(&mut self, file: u32, budget: &Budget) -> Result<()> {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

        let index = self.index;
        let probes = AtomicUsize::new(0);
        let known = |name: &str| {
            name.len() <= 2048
                && probes.fetch_add(1, Relaxed) < MAX_LOOKUPS
                && index.locate(name).is_some()
        };
        let resolver = Resolver::new(self.db).with_type_catalog(&known);
        let mut seen = HashSet::new();
        let mut queue = VecDeque::new();
        for (local, symbol) in self.db.unit(file).symbols.iter().enumerate() {
            if symbol.kind.is_type() && !symbol.parents.is_empty() {
                queue.push_back(SymbolId {
                    file,
                    local: local as u32,
                });
            }
        }
        while let Some(owner) = queue.pop_front() {
            budget.check()?;
            if self.full() || seen.len() >= MAX_LOOKUPS {
                break;
            }
            if !seen.insert(owner) {
                continue;
            }
            for (name, resolved) in resolver.direct_super_types(owner) {
                if let Some(parent) = resolved {
                    if !seen.contains(&parent) && queue.len() < MAX_LOOKUPS {
                        queue.push_back(parent);
                    }
                } else if !name.is_empty() && !rivo_java_se::is_platform_type(&name) {
                    self.include(&name);
                }
            }
        }
        Ok(())
    }

    fn imports(&mut self, file: u32, budget: &Budget) -> Result<()> {
        let unit = self.db.unit(file);
        let mut prefixes = Vec::new();
        if !unit.package.is_empty() {
            prefixes.push(unit.package.as_str());
        }
        for import in &unit.imports {
            budget.check()?;
            if import.is_static
                && let Some((owner, _)) = import.path.rsplit_once('.')
            {
                self.include(owner);
            }
            if let Some(star) = import.path.strip_suffix(".*") {
                if prefixes.len() < 256 && star.len() <= 2048 && !star.starts_with("java.") {
                    prefixes.push(star);
                }
            } else {
                self.include(&import.path);
            }
        }
        // A fully qualified annotation is a scoped identifier. There need
        // not be a corresponding import or unqualified type occurrence.
        for s in &unit.symbols {
            if self.full() {
                break;
            }
            for annotation in &s.annotations {
                if annotation.name.contains('.') {
                    self.include(&annotation.name);
                }
            }
        }
        let resolver = Resolver::new(self.db);
        let mut tried = HashSet::new();
        for (n, r) in unit.refs.iter().enumerate() {
            if n % 128 == 0 {
                budget.check()?;
            }
            if self.full() {
                break;
            }
            if r.kind == UseKind::Value
                && matches!(r.receiver, Expr::Ref(_))
                && let Some(name) = self.db.dotted_value(RefId {
                    file,
                    local: n as u32,
                })
            {
                self.include(&name);
            }
            if let Expr::Typed(ty) = &r.receiver {
                let raw = ty.split('<').next().unwrap_or(ty);
                self.include(raw);
                // A nested Java type may be spelled Outer.Inner after an
                // import of Outer alone. Preserve that qualification when
                // deciding which additional signatures to read.
                if raw.contains('.')
                    && raw.len() <= 2048
                    && raw.starts_with(char::is_uppercase)
                    && tried.insert(raw)
                {
                    let qualified = resolver.type_name(
                        SymbolId {
                            file,
                            local: r.owner().unwrap_or(0),
                        },
                        raw,
                    );
                    if qualified != raw {
                        self.include(&qualified);
                    } else {
                        for prefix in &prefixes {
                            if self.full() {
                                break;
                            }
                            self.include(&format!("{prefix}.{raw}"));
                        }
                    }
                }
            }
            if !matches!(r.kind, UseKind::Type | UseKind::New | UseKind::Value)
                || !matches!(r.receiver, Expr::Unqualified)
                || r.name.len() > 2048
                || !tried.insert(r.name.as_str())
            {
                continue;
            }
            if unit.package.is_empty() {
                self.include(&r.name);
            }
            for prefix in &prefixes {
                if self.full() {
                    break;
                }
                self.include(&format!("{prefix}.{}", r.name));
            }
        }
        Ok(())
    }

    fn signature(&mut self, ty: &str) {
        for token in ty.split(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '_' | '$'))) {
            if self.full() {
                break;
            }
            if token.contains('.') {
                self.include(token.trim_end_matches('.'));
            }
        }
    }

    fn follow(
        &mut self,
        class: &Unit,
        used: &HashSet<&str>,
        annotations_first: bool,
        budget: &Budget,
    ) -> Result<()> {
        for (n, member) in class.symbols.iter().enumerate() {
            if n % 128 == 0 {
                budget.check()?;
            }
            if self.full() {
                break;
            }
            // Meta-annotations are declarations too. Follow them in the
            // same module selection, with the same byte and class limits.
            if !annotations_first && member.kind == Kind::Annotation {
                for annotation in &member.annotations {
                    self.include(&annotation.name);
                }
            }
            for ty in &member.parents {
                self.signature(ty);
            }
            if member.kind != Kind::Constructor
                && member.name != "close"
                && !used.contains(member.name.as_str())
            {
                continue;
            }
            for ty in class.declared_exceptions(n as u32) {
                self.include(ty);
            }
            self.signature(&member.ty);
            for p in &member.params {
                self.signature(&p.ty);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose<'a> {
    Outgoing(&'a std::collections::BTreeSet<RefId>),
    Diagnostics,
    CallSite,
    Override,
}

pub(super) fn overlay(
    index: &Index,
    project: &Project,
    db: &Arc<Snapshot>,
    file: u32,
    purpose: Purpose<'_>,
    budget: &Budget,
) -> Result<Arc<Snapshot>> {
    if let Purpose::Outgoing(sites) = purpose {
        return outgoing::resolve(index, project, db, file, sites, budget);
    }
    let unit = db.unit(file);
    let mut needed = Needed {
        index,
        db,
        seen: HashSet::new(),
        pending: VecDeque::new(),
        lookups: 0,
    };
    needed.super_types(file, budget)?;
    if purpose != Purpose::Override {
        needed.imports(file, budget)?;
    }
    if needed.pending.is_empty() {
        return Ok(db.clone());
    }
    let used = unit
        .refs
        .iter()
        .map(|r| r.name.as_str())
        .chain(
            unit.symbols
                .iter()
                .filter(|s| s.kind == Kind::Method)
                .map(|s| s.name.as_str()),
        )
        .collect();
    let mut extra: Vec<rivo_java::Source> = Vec::new();
    let (mut bytes, mut symbols) = (0, 0);
    let view = if purpose == Purpose::Diagnostics {
        View::Binding
    } else {
        View::CallBinding
    };
    // A meta-annotation is part of the declaration being inspected. In
    // particular, importing a method with many overloads must not consume
    // the class allowance before an annotation's own type can be resolved.
    // Drain those edges before expanding member signatures. Keep the
    // existing call/override traversal and all resource caps intact.
    let annotations_first = purpose == Purpose::Diagnostics;
    let mut expanded = 0;
    loop {
        budget.check()?;
        let Some((name, loc)) = needed.pending.pop_front() else {
            if !annotations_first || needed.full() || expanded == extra.len() {
                break;
            }
            needed.follow(&extra[expanded].unit, &used, true, budget)?;
            expanded += 1;
            continue;
        };
        let Some(decl) = index
            .archives
            .declaration_in(project, &name, loc, view, budget)?
        else {
            continue;
        };
        bytes += decl.bytes;
        symbols += decl.unit.symbols.len();
        if bytes > MAX_BYTES || symbols > MAX_SYMBOLS {
            break;
        }
        if annotations_first {
            for member in decl
                .unit
                .symbols
                .iter()
                .filter(|m| m.kind == Kind::Annotation)
            {
                for annotation in &member.annotations {
                    if needed.full() {
                        break;
                    }
                    needed.include(&annotation.name);
                }
            }
        } else {
            needed.follow(&decl.unit, &used, false, budget)?;
        }
        extra.push(decl);
    }
    if extra.is_empty() {
        return Ok(db.clone());
    }
    Ok(Arc::new(db.with_declarations(extra, budget)?))
}
