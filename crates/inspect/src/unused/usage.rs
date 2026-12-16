//! Bounded cross-file evidence for unused declarations. The local check for
//! unread parameters does not require a search for calls to their method.
use super::{REFERENCE_LIMIT, spring};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{RefId, Resolver, Snapshot, SymbolId};
use rivo_syntax::{Kind, Symbol, UseKind};
use std::collections::HashSet;

// IDEA's Java on-the-fly inspection stops searching widely visible methods
// after ten source files containing that name. Count files, not overloads.
const PUBLIC_SEARCH_FILES: usize = 10;

fn expensive(db: &Snapshot, s: &Symbol, refs: &[RefId]) -> bool {
    if refs.len() > REFERENCE_LIMIT {
        return true;
    }
    if s.kind != Kind::Method || !(s.has_flag("public") || s.has_flag("protected")) {
        return false;
    }
    let declarations = db.named(&s.name);
    if declarations.len() + refs.len() <= PUBLIC_SEARCH_FILES {
        return false;
    }
    if declarations.len() > REFERENCE_LIMIT {
        return true;
    }
    let mut files = HashSet::new();
    declarations
        .iter()
        .map(|d| d.file)
        .chain(refs.iter().map(|v| v.file))
        .any(|file| {
            !db.path(file).ends_with(".class")
                && files.insert(file)
                && files.len() > PUBLIC_SEARCH_FILES
        })
}

/// A lone constructor follows the class's reachability. A sole private
/// constructor can intentionally prohibit instantiation. For overloads the
/// actual invocation or constructor reference determines the signature.
pub(super) fn check_constructor(db: &Snapshot, id: SymbolId, unused_types: &HashSet<u32>) -> bool {
    let s = db.symbol(id);
    let constructors = db.named(&s.name);
    if constructors.len() > REFERENCE_LIMIT {
        return false;
    }
    let overloaded = constructors.iter().any(|&other| {
        other.file == id.file
            && other != id
            && db.symbol(other).kind == Kind::Constructor
            && db.symbol(other).owner == s.owner
    });
    overloaded
        || (!s.has_flag("private") && s.owner.is_some_and(|owner| unused_types.contains(&owner)))
}

fn possible_use(r: &mut Resolver<'_>, id: SymbolId, site: RefId, level: Option<u16>) -> bool {
    let db = r.db;
    let s = db.symbol(id);
    let v = db.reference(site);
    if s.kind == Kind::Constructor
        && db
            .unit(site.file)
            .constructor_reference_at(v.at.start)
            .is_some()
    {
        return r
            .constructor_reference(site)
            .is_none_or(|target| target == id);
    }
    match s.kind {
        Kind::Method
            if !matches!(
                v.kind,
                UseKind::Call | UseKind::MethodRef | UseKind::MethodLookup
            ) =>
        {
            return false;
        }
        Kind::Constructor
            if !matches!(
                v.kind,
                UseKind::New | UseKind::MethodRef | UseKind::ClassLookup
            ) =>
        {
            // Keep a potentially reflective use with no target information.
            return v.kind == UseKind::Value;
        }
        k if k.is_type()
            && !matches!(
                v.kind,
                UseKind::Type | UseKind::New | UseKind::Value | UseKind::ClassLookup
            ) =>
        {
            return false;
        }
        _ => {}
    }
    if matches!(v.kind, UseKind::MethodLookup | UseKind::ClassLookup) {
        return r.lookup_may_reference(
            site,
            db.owner_type(id)
                .filter(|_| s.kind == Kind::Constructor)
                .unwrap_or(id),
        );
    }
    // JLS 6.6.1 confines direct access to the enclosing top level type.
    // Nested classes share the same compilation unit. Reflective lookups
    // above and Spring accessors below can cross this boundary.
    if s.kind == Kind::Method && s.has_flag("private") && site.file != id.file {
        return false;
    }
    if s.kind.callable()
        && matches!(v.kind, UseKind::Call | UseKind::New)
        && v.args.len() != s.params.len()
        && !(s.params.last().is_some_and(|p| p.ty.ends_with("..."))
            && v.args.len() + 1 >= s.params.len())
    {
        return false;
    }
    if let Some(d) = r.definition(site) {
        return d.symbol == id
            || (s.kind.is_type()
                && db.symbol(d.symbol).kind == Kind::Constructor
                && db.owner_type(d.symbol) == Some(id));
    }
    // A resolved platform method is not an ambiguous project call.
    s.kind != Kind::Method || r.api_method(site, level).is_none()
}

pub(super) fn unreferenced(
    r: &mut Resolver<'_>,
    id: SymbolId,
    level: Option<u16>,
    budget: &Budget,
) -> Result<bool> {
    let db = r.db;
    let s = db.symbol(id);
    let refs = db.references_named(&s.name);
    if expensive(db, s, refs) {
        return Ok(false);
    }
    for (index, &site) in refs.iter().enumerate() {
        if index.is_multiple_of(64) {
            budget.check()?;
        }
        if possible_use(r, id, site, level) {
            return Ok(false);
        }
    }
    match s.kind {
        Kind::Method => Ok(!spring::invoked(r, id, budget)?),
        Kind::Constructor => Ok(r.delegated_by(id, budget)?.is_empty()),
        _ => Ok(true),
    }
}
