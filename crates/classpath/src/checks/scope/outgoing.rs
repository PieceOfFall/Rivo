//! Resolve the inputs of call expressions, not the set of imports in the file.
//! A resolved overload supplies the type of the next receiver. Reading the
//! signatures of *all* overloads would expand unrelated generic return types
//! before the call can be bound (notably for fluent assertion libraries).
use super::{Index, MAX_BYTES, MAX_LOOKUPS, MAX_SYMBOLS, Needed, View};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{RefId, Resolver, Snapshot};
use rivo_syntax::{Expr, UseKind};
use std::{
    collections::{BTreeSet, HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

pub(super) fn resolve(
    index: &Index,
    project: &Project,
    original: &Arc<Snapshot>,
    file: u32,
    sites: &BTreeSet<RefId>,
    budget: &Budget,
) -> Result<Arc<Snapshot>> {
    let mut db = original.clone();
    let mut seen = HashSet::new();
    let mut lookups = 0;
    let (mut bytes, mut symbols) = (0, 0);
    let probes = AtomicUsize::new(0);
    let known = |name: &str| {
        name.len() <= 2048
            && probes.fetch_add(1, Relaxed) < MAX_LOOKUPS
            && index.locate(name).is_some()
    };
    // Each pass adds at least one new declaration, with a single cumulative
    // class, byte, symbol and lookup limit for the entire caller scope.
    loop {
        budget.check()?;
        let mut needed = Needed {
            index,
            db: &db,
            seen,
            pending: VecDeque::new(),
            lookups,
        };
        if needed.full() {
            break;
        }
        if needed.seen.is_empty() {
            needed.super_types(file, budget)?;
        }
        let mut resolver = Resolver::new(&db).with_type_catalog(&known);
        let mut bare = HashSet::new();
        for &at in sites.iter().filter(|s| s.file == file) {
            budget.check()?;
            if needed.full() {
                break;
            }
            let site = db.reference(at);
            let (receiver, args) = resolver.call_types(at);
            if let Some(ty) = receiver {
                needed.signature(&ty);
            }
            for arg in args.into_iter().flatten() {
                needed.signature(&arg);
            }
            if site.kind == UseKind::MethodRef {
                for ty in resolver.functional_dependencies(file, site.owner(), site.at.start) {
                    needed.signature(&ty);
                }
            }
            if matches!(site.kind, UseKind::New | UseKind::Value | UseKind::Type)
                && let Some(ty) = resolver.inferred_type(at)
            {
                needed.signature(&ty);
            }
            if site.kind == UseKind::Value
                && let Some(name) = db.dotted_value(at)
            {
                needed.include(&name);
            }
            if site.receiver == Expr::Unqualified {
                bare.insert(site.name.as_str());
            }
        }
        if !bare.is_empty() {
            for import in &db.unit(file).imports {
                if needed.full() {
                    break;
                }
                if import.is_static
                    && let Some((owner, name)) = import.path.rsplit_once('.')
                    && (name == "*" || bare.contains(name))
                {
                    needed.include(owner);
                }
            }
        }
        let mut extra = Vec::new();
        while let Some((name, loc)) = needed.pending.pop_front() {
            budget.check()?;
            let Some(decl) =
                index
                    .archives
                    .declaration_in(project, &name, loc, View::CallBinding, budget)?
            else {
                continue;
            };
            bytes += decl.bytes;
            symbols += decl.unit.symbols.len();
            if bytes > MAX_BYTES || symbols > MAX_SYMBOLS {
                break;
            }
            // Applicable methods and conversions can be inherited. Include
            // parents now, then let the resolver select the next signature.
            for class in decl.unit.symbols.iter().filter(|s| s.kind.is_type()) {
                for parent in &class.parents {
                    needed.signature(parent);
                }
            }
            extra.push(decl);
        }
        if extra.is_empty() {
            break;
        }
        seen = needed.seen;
        lookups = needed.lookups;
        db = Arc::new(db.with_declarations(extra, budget)?);
    }
    Ok(db)
}
