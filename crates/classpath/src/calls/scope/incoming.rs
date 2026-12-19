//! Resolve only expressions needed to distinguish incoming call sites. The
//! body of the callee has no bearing on the type arguments supplied by callers.
use super::{MAX_NODES, MAX_REFERENCES};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{RefId, Resolver, Snapshot, SymbolId};
use rivo_syntax::{Expr, UseKind};
use std::collections::{BTreeSet, VecDeque};

pub(super) fn inputs(
    db: &Snapshot,
    at: RefId,
    refs: &mut BTreeSet<RefId>,
    budget: &Budget,
) -> Result<()> {
    if !refs.insert(at) {
        return Ok(());
    }
    let mut pending = Vec::new();
    let site = db.reference(at);
    pending.push(&site.receiver);
    pending.extend(site.args.iter().take(MAX_REFERENCES));
    let mut visited = 0;
    while let Some(expr) = pending.pop() {
        if visited % 128 == 0 {
            budget.check()?;
        }
        if refs.len() >= MAX_REFERENCES || visited >= MAX_REFERENCES {
            break;
        }
        visited += 1;
        match expr {
            Expr::Ref(start) | Expr::ArrayItem(start, _) => {
                if let Some(id) = db.reference_at(at.file, *start)
                    && refs.insert(id)
                {
                    let input = db.reference(id);
                    pending.push(&input.receiver);
                    pending.extend(
                        input
                            .args
                            .iter()
                            .take(MAX_REFERENCES.saturating_sub(pending.len())),
                    );
                }
            }
            Expr::Operation(op) => {
                pending.push(&op.left);
                pending.push(&op.right);
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn references(
    db: &Snapshot,
    root: SymbolId,
    levels: usize,
    mut classes: Option<&mut BTreeSet<String>>,
    budget: &Budget,
) -> Result<BTreeSet<RefId>> {
    let mut refs = BTreeSet::new();
    let mut r = Resolver::new(db);
    let mut queue = VecDeque::from([(root, 0)]);
    let mut seen = BTreeSet::new();
    let mut visited = 0;
    while let Some((id, level)) = queue.pop_front() {
        budget.check()?;
        if seen.len() >= MAX_NODES || visited >= MAX_REFERENCES || refs.len() >= MAX_REFERENCES {
            break;
        }
        if !seen.insert(id) {
            continue;
        }
        if let Some(classes) = classes.as_deref_mut() {
            contracts(db, id, classes, budget)?;
        }
        for &at in db.references_named(&db.symbol(id).name) {
            if visited % 128 == 0 {
                budget.check()?;
            }
            if visited >= MAX_REFERENCES || refs.len() >= MAX_REFERENCES {
                break;
            }
            visited += 1;
            let site = db.reference(at);
            if !matches!(site.kind, UseKind::Call | UseKind::New | UseKind::MethodRef) {
                continue;
            }
            let binding = r.definition(at);
            if binding.is_none() {
                inputs(db, at, &mut refs, budget)?;
            }
            if level + 1 >= levels || queue.len() >= MAX_NODES {
                continue;
            }
            if let Some(def) = binding
                && def.symbol != id
                && !r.overrides(def.symbol, id)
                && !r.overrides(id, def.symbol)
            {
                continue;
            }
            if let Some(local) = site.owner() {
                queue.push_back((
                    SymbolId {
                        file: at.file,
                        local,
                    },
                    level + 1,
                ));
            }
        }
    }
    Ok(refs)
}

/// Match the hierarchy of the selected SDK's actual declarations. The
/// project's compilation release can differ, for example --release 8 on
/// a JDK where List now extends an intermediate SequencedCollection.
pub(super) fn sdk_path(
    classes: &mut BTreeSet<String>,
    base: &str,
    owner: &str,
    release: Option<u16>,
    budget: &Budget,
) -> Result<()> {
    let mut pending = VecDeque::from([base.to_owned()]);
    let mut visited = BTreeSet::new();
    while let Some(name) = pending.pop_front() {
        budget.check()?;
        if classes.len() >= super::super::MAX_CLASSES {
            break;
        }
        if name == owner
            || !visited.insert(name.clone())
            || rivo_java_se::reference_assignable(&name, owner, release) != Some(true)
        {
            continue;
        }
        classes.insert(name.clone());
        if let Some(ty) = rivo_java_se::generics::class(&name, release) {
            pending.extend(ty.parents.iter().map(|parent| parent.name.clone()));
        }
    }
    Ok(())
}

pub(super) fn object_method(name: &str, arity: Option<usize>, release: Option<u16>) -> bool {
    rivo_java_se::generics::class("java.lang.Object", release).is_some_and(|object| {
        object.methods(name).any(|method| {
            !method.is_static
                && arity.is_none_or(|n| method.signature().is_some_and(|s| s.inputs.len() == n))
        })
    })
}

/// An incoming override may have no explicit receiver of its SDK base
/// type in the project. Load only paths with a possible matching method.
/// The ordinary Java resolver checks the full signature afterwards.
pub(super) fn contracts(
    db: &Snapshot,
    id: SymbolId,
    classes: &mut BTreeSet<String>,
    budget: &Budget,
) -> Result<()> {
    let method = db.symbol(id);
    if method.kind != rivo_syntax::Kind::Method
        || method.has_flag("private")
        || method.has_flag("static")
    {
        return Ok(());
    }
    let Some(owner) = db.owner_type(id) else {
        return Ok(());
    };
    let release = db.release(id.file);
    if db.unit(id.file).lang == rivo_syntax::Lang::Java
        && !classes.contains("java.lang.Object")
        && object_method(&method.name, Some(method.params.len()), release)
    {
        classes.insert("java.lang.Object".into());
    }
    if db.symbol(owner).parents.is_empty() {
        return Ok(());
    }
    let name = db.fqn(owner);
    let mut pending = VecDeque::new();
    for mut base in Resolver::new(db).assignable_types(&name) {
        if base == name || !db.types_named(&base).is_empty() {
            continue;
        }
        if !base.contains('.') {
            base.insert_str(0, "java.lang.");
        }
        if base.starts_with("java.") || base.starts_with("javax.") {
            pending.push_back((base.clone(), base));
        }
    }
    // The declarations are read from the running SDK. Its intermediate
    // interfaces may differ from those in the project's release catalog.
    let release = if pending.is_empty() {
        return Ok(());
    } else {
        rivo_toolchain::jdk::java_home()
            .and_then(|path| rivo_toolchain::jdk::major(&path))
            .or(release)
    };
    let mut seen = BTreeSet::new();
    while let Some((start, name)) = pending.pop_front() {
        budget.check()?;
        if seen.len() >= MAX_NODES || classes.len() >= super::super::MAX_CLASSES {
            break;
        }
        if !seen.insert((start.clone(), name.clone())) {
            continue;
        }
        let Some(api) = rivo_java_se::generics::class_for_inheritance(&name, release) else {
            continue;
        };
        if api.methods(&method.name).any(|m| {
            !m.is_static
                && m.signature()
                    .is_some_and(|s| s.inputs.len() == method.params.len())
        }) {
            classes.insert(name.clone());
            sdk_path(classes, &start, &name, release, budget)?;
        }
        for parent in &api.parents {
            pending.push_back((start.clone(), parent.name.clone()));
        }
    }
    Ok(())
}
