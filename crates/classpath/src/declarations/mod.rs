//! Read-only signatures shared by search, call traversal and diagnostics.
//! Entries belong to an immutable catalog. Replacing an archive retires
//! source attachments and compiled signatures together.
pub(super) mod binary;

use crate::archive::{Location, Set};
use anyhow::{Context, Result};
use rivo_core::{Budget, Project, slash};
use rivo_java::Source;
use rivo_syntax::{Lang, Unit, parse_library};
use std::path::Path;
use std::{collections::HashMap, sync::Arc};

pub(super) const MAX_CLASSES: usize = 96;
pub(super) const MAX_BYTES: u64 = 12 << 20;
pub(super) const MAX_SYMBOLS: usize = 65_536;
pub(super) const MAX_ENTRY: u64 = 2 << 20;

/// Call navigation can read private JVM declarations. Normal completion,
/// source diagnostics and binding must never observe the expanded scope.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum View {
    Binding,
    /// Only for matching a compiled member to an SDK source range.
    SdkMirror,
    /// Keep the same access boundary as Binding, with enough JVM
    /// information to find the matching navigation element afterwards.
    CallBinding,
    CallTarget,
    /// Javadoc first resolves private members, including fields, and
    /// subsequently checks accessibility at the documented declaration.
    Documentation,
}

#[derive(Default)]
pub(super) struct Cache {
    entries: HashMap<(Location, View), Declaration>,
    bytes: u64,
    symbols: usize,
}
#[derive(Clone)]
pub(super) struct Declaration {
    pub unit: Arc<Unit>,
    pub bytes: u64,
}

pub(super) fn relative(project: &Path, path: &Path) -> String {
    for (n, ancestor) in project.ancestors().enumerate() {
        if let Ok(remainder) = path.strip_prefix(ancestor) {
            return "../".repeat(n) + &slash(remainder);
        }
    }
    slash(path)
}

impl Set {
    pub(super) fn declaration(
        &self,
        project: &Project,
        name: &str,
        loc: Location,
        budget: &Budget,
    ) -> Result<Option<Source>> {
        self.declaration_in(project, name, loc, View::Binding, budget)
    }

    pub(super) fn declaration_in(
        &self,
        project: &Project,
        name: &str,
        loc: Location,
        view: View,
        budget: &Budget,
    ) -> Result<Option<Source>> {
        let Some(decl) = self.signature_in(name, &loc, MAX_ENTRY, view, budget)? else {
            return Ok(None);
        };
        if decl.unit.symbols.len() > MAX_SYMBOLS {
            return Ok(None);
        }
        let path = format!(
            "{}!/{}",
            relative(project.root(), &self.roots[loc.root].path),
            loc.entry
        );
        Ok(Some(Source {
            path,
            unit: decl.unit,
            bytes: decl.bytes,
        }))
    }

    pub(super) fn signature(
        &self,
        name: &str,
        loc: &Location,
        limit: u64,
        budget: &Budget,
    ) -> Result<Option<Declaration>> {
        self.signature_in(name, loc, limit, View::Binding, budget)
    }

    pub(super) fn signature_in(
        &self,
        name: &str,
        loc: &Location,
        limit: u64,
        view: View,
        budget: &Budget,
    ) -> Result<Option<Declaration>> {
        budget.check()?;
        let mirror = view == View::SdkMirror && !loc.binary() && self.roots[loc.root].sdk();
        let key = (
            loc.clone(),
            if loc.binary() || mirror {
                view
            } else {
                View::Binding
            },
        );
        let lock = || {
            self.declarations
                .try_lock_for(budget.remaining())
                .context("Library signatures busy")
        };
        if let Some(hit) = lock()?.entries.get(&key).cloned() {
            return Ok((hit.bytes <= limit).then_some(hit));
        }
        let data = self.content(loc, budget)?;
        let bytes = data.len() as u64;
        if bytes > limit {
            return Ok(None);
        }
        let mut unit = if loc.binary() {
            match view {
                View::SdkMirror => return Ok(None),
                View::Binding | View::CallBinding | View::Documentation => {
                    binary::unit(name, &data, view, budget)?
                }
                View::CallTarget => binary::call_unit(name, &data, budget)?,
            }
        } else {
            let Some(lang) = Lang::for_path(&loc.entry) else {
                return Ok(None);
            };
            let text = std::str::from_utf8(&data)?;
            if mirror && lang == Lang::Java {
                rivo_syntax::parse_java_mirror(text, budget)?
            } else {
                parse_library(lang, text, budget)?
            }
        };
        budget.check()?;
        // A library's internal calls must never become project usages.
        unit.discard_references();
        let symbols = unit.symbols.len();
        let result = Declaration {
            unit: Arc::new(unit),
            bytes,
        };
        if bytes <= MAX_ENTRY && symbols <= MAX_SYMBOLS {
            let mut cache = lock()?;
            if let Some(existing) = cache.entries.get(&key) {
                return Ok(Some(existing.clone()));
            }
            if cache.entries.len() >= MAX_CLASSES
                || cache.bytes + bytes > MAX_BYTES
                || cache.symbols + symbols > MAX_SYMBOLS
            {
                *cache = Cache::default();
            }
            cache.bytes += bytes;
            cache.symbols += symbols;
            cache.entries.insert(key, result.clone());
        }
        Ok(Some(result))
    }
}
