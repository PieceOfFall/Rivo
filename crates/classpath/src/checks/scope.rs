//! Add only the ABI needed by this file. No library references, source
//! attachments or unrelated overloads enter the persistent project index.
use super::index::Index;
use crate::{
    archive::Location,
    declarations::{MAX_BYTES, MAX_CLASSES, MAX_SYMBOLS},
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

    fn follow(&mut self, class: &Unit, used: &HashSet<&str>, budget: &Budget) -> Result<()> {
        for (n, member) in class.symbols.iter().enumerate() {
            if n % 128 == 0 {
                budget.check()?;
            }
            if self.full() {
                break;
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

pub(super) fn overlay(
    index: &Index,
    project: &Project,
    db: &Arc<Snapshot>,
    file: u32,
    budget: &Budget,
) -> Result<Arc<Snapshot>> {
    let unit = db.unit(file);
    let mut needed = Needed {
        index,
        db,
        seen: HashSet::new(),
        pending: VecDeque::new(),
        lookups: 0,
    };
    needed.imports(file, budget)?;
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
    let mut extra = Vec::new();
    let (mut bytes, mut symbols) = (0, 0);
    while let Some((name, loc)) = needed.pending.pop_front() {
        budget.check()?;
        let Some(decl) = index.archives.declaration(project, &name, loc, budget)? else {
            continue;
        };
        bytes += decl.bytes;
        symbols += decl.unit.symbols.len();
        if bytes > MAX_BYTES || symbols > MAX_SYMBOLS {
            break;
        }
        needed.follow(&decl.unit, &used, budget)?;
        extra.push(decl);
    }
    if extra.is_empty() {
        return Ok(db.clone());
    }
    Ok(Arc::new(db.with_declarations(extra, budget)?))
}
