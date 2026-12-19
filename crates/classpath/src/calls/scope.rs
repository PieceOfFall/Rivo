//! Collect a bounded neighborhood of receiver expressions. In particular,
//! overloaded methods may need a library return type before binding succeeds.
mod incoming;
use crate::{catalog::Catalog, documentation::qualify};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{CallOptions, Direction, RefId, Resolver, Snapshot, SymbolId};
use rivo_syntax::{Expr, Kind, UseKind};
use std::collections::{BTreeSet, VecDeque};

const MAX_NODES: usize = 256;
const MAX_REFERENCES: usize = 8192;

#[derive(Default)]
pub(super) struct Seed {
    primary: Option<u32>,
    parents: BTreeSet<u32>,
    // A compiler or SDK extension may define supertypes outside the
    // Java SE signature table. Keep the original declaration in scope.
    contract_owners: BTreeSet<SymbolId>,
    constructors: BTreeSet<SymbolId>,
    refs: BTreeSet<RefId>,
    // SDK receivers do not require scanning a project compiler classpath.
    platform_refs: BTreeSet<RefId>,
    classes: BTreeSet<String>,
}

impl Seed {
    pub fn is_empty(&self) -> bool {
        self.parents.is_empty()
            && self.constructors.is_empty()
            && self.refs.is_empty()
            && self.platform_refs.is_empty()
            && self.classes.is_empty()
    }

    /// Start in the caller's compile scope. An external query has no
    /// project file of its own, so select files that actually call its name.
    pub fn callers(&self) -> impl Iterator<Item = (u32, bool)> + '_ {
        let mut seen = BTreeSet::new();
        self.primary
            .into_iter()
            .chain(self.parents.iter().copied())
            .chain(self.refs.iter().map(|id| id.file))
            .filter(move |id| seen.insert(*id))
            .take(6)
            .map(move |id| {
                (
                    id,
                    self.parents.contains(&id) && !self.refs.iter().any(|r| r.file == id),
                )
            })
    }

    pub fn from_target(
        db: &Snapshot,
        root: SymbolId,
        project_files: usize,
        direction: Direction,
        options: &CallOptions,
        budget: &Budget,
    ) -> Result<Self> {
        let mut seed = Self::default();
        let idea_compat = options.idea_compat;
        // A path has to be resolved even if depth is zero at its endpoint.
        let levels = options.depth.saturating_add(options.tree_path.len()).min(7);
        if levels == 0 {
            return Ok(seed);
        }
        let method = db.symbol(root);
        if idea_compat
            && method.kind == Kind::Method
            && !method.has_flag("static")
            && !method.has_flag("private")
        {
            // Override search needs the full hierarchy even when no
            // project reference names the method (e.g. an abstract hook
            // called only in a library's template method).
            let resolver = Resolver::new(db);
            let needs_parents = |id| {
                db.owner_type(id)
                    .is_some_and(|owner| !resolver.hierarchy_resolved(owner))
            };
            if direction == Direction::Incoming
                && (root.file as usize) < project_files
                && needs_parents(root)
            {
                seed.parents.insert(root.file);
                if let Some(owner) = db.owner_type(root) {
                    seed.contract_owners.insert(owner);
                }
            }
            if direction == Direction::Outgoing
                && root.file as usize >= project_files
                && !method.has_flag("final")
                && db
                    .owner_type(root)
                    .is_some_and(|owner| !rivo_java_se::is_platform_type(&db.fqn(owner)))
            {
                for &candidate in db.named(&method.name).iter().take(MAX_REFERENCES) {
                    budget.check()?;
                    let item = db.symbol(candidate);
                    if (candidate.file as usize) < project_files
                        && item.kind == Kind::Method
                        && item.params.len() == method.params.len()
                        && !item.has_flag("private")
                        && !item.has_flag("static")
                        && needs_parents(candidate)
                    {
                        seed.parents.insert(candidate.file);
                        if seed.parents.len() == 6 {
                            break;
                        }
                    }
                }
            }
        }
        if idea_compat && direction == Direction::Incoming && root.file as usize >= project_files {
            incoming::contracts(db, root, &mut seed.classes, budget)?;
        }
        if root.file as usize >= project_files {
            if direction == Direction::Outgoing
                && let Some(owner) = Resolver::new(db).constructor_owner(root)
            {
                seed.constructors.insert(owner);
            }
            let name = db.fqn(root);
            if let Some((owner, member)) = name.rsplit_once('.') {
                seed.classes.insert(owner.to_owned());
                if direction == Direction::Incoming {
                    let platform = rivo_java_se::is_platform_type(owner);
                    let sdk = platform
                        .then(rivo_toolchain::jdk::java_home)
                        .flatten()
                        .and_then(|home| rivo_toolchain::jdk::major(&home));
                    let mut resolver = Resolver::new(db);
                    for &id in db.references_named(member).iter().take(MAX_REFERENCES) {
                        budget.check()?;
                        if matches!(
                            db.reference(id).kind,
                            UseKind::Call | UseKind::MethodRef | UseKind::New
                        ) {
                            if platform {
                                // A reference to Collection.stream can be typed as List.
                                // Supply that actual declaration to the resolver, keeping
                                // SDK-only queries independent of module classpath scans.
                                if let Some(ty) = resolver.receiver_type(id) {
                                    let base = ty.split('<').next().unwrap_or(&ty);
                                    incoming::sdk_path(
                                        &mut seed.classes,
                                        base,
                                        owner,
                                        sdk,
                                        budget,
                                    )?;
                                } else if matches!(
                                    db.reference(id).receiver,
                                    Expr::Ref(_) | Expr::ArrayItem(..)
                                ) && seed.platform_refs.len() < MAX_REFERENCES
                                {
                                    incoming::inputs(db, id, &mut seed.platform_refs, budget)?;
                                }
                            } else {
                                seed.refs.insert(id);
                            }
                        }
                    }
                }
            }
            return Ok(seed);
        }
        if direction == Direction::Incoming {
            seed.refs = incoming::references(
                db,
                root,
                levels,
                idea_compat.then_some(&mut seed.classes),
                budget,
            )?;
            return Ok(seed);
        }
        seed.primary = Some(root.file);
        let mut r = Resolver::new(db);
        let mut queue = VecDeque::from([(root, 0)]);
        let mut seen = BTreeSet::new();
        let mut visited = 0;
        while let Some((id, level)) = queue.pop_front() {
            budget.check()?;
            if seen.len() >= MAX_NODES || visited >= MAX_REFERENCES {
                break;
            }
            if !seen.insert(id) {
                continue;
            }
            let item = db.symbol(id);
            if let Some(class) = r.constructor_owner(id) {
                // The constructor owner must be expanded in the catalog's
                // import scope, including implicit java.lang interfaces.
                seed.constructors.insert(class);
                if level + 1 < levels
                    && queue.len() < MAX_NODES
                    && let Some(delegate) = r.constructor_delegate(id)
                {
                    queue.push_back((delegate, level + 1));
                }
            }
            let unit = db.unit(id.file);
            for (i, site) in unit.refs.iter().enumerate() {
                if i % 512 == 0 {
                    budget.check()?;
                }
                if site.owner() != Some(id.local) {
                    let field = !idea_compat
                        && item.kind == Kind::Class
                        && site.owner().is_some_and(|local| {
                            let member = &unit.symbols[local as usize];
                            member.owner == Some(id.local)
                                && member.kind == Kind::Field
                                && !member.has_flag("static")
                        });
                    if !field {
                        continue;
                    }
                }
                visited += 1;
                if visited > MAX_REFERENCES {
                    break;
                }
                let at = RefId {
                    file: id.file,
                    local: i as u32,
                };
                let call = matches!(site.kind, UseKind::Call | UseKind::New | UseKind::MethodRef);
                if call
                    && let Some(def) = r.definition(at)
                    && def.parameter.is_none()
                {
                    if level + 1 < levels && queue.len() < MAX_NODES {
                        queue.push_back((def.symbol, level + 1));
                    }
                    continue;
                }
                if call || (site.kind == UseKind::Value && site.receiver != Expr::Unqualified) {
                    seed.refs.insert(at);
                }
            }
            if level + 1 >= levels {
                continue;
            }
            if item.kind == Kind::Method && !item.has_flag("static") && !item.has_flag("private") {
                for &candidate in db.named(&item.name).iter().take(4096) {
                    if queue.len() >= MAX_NODES {
                        break;
                    }
                    if r.overrides(candidate, id) {
                        queue.push_back((candidate, level + 1));
                    }
                }
            }
        }
        Ok(seed)
    }

    pub fn classes(
        &self,
        db: &Snapshot,
        catalog: &Catalog,
        budget: &Budget,
    ) -> Result<BTreeSet<String>> {
        let mut result = self.classes.clone();
        let mut r = Resolver::new(db);
        let mut constructors = self.constructors.clone();
        let mut owners = self.contract_owners.clone();
        for &id in self.refs.iter().chain(&self.platform_refs) {
            budget.check()?;
            let site = db.reference(id);
            let unit = db.unit(id.file);
            let ty = if site.kind == UseKind::New {
                result.insert("java.lang.Object".into());
                r.inferred_type(id)
            } else {
                r.receiver_type(id)
            };
            // The implicit superclass is absent from the declared parent
            // list. Load it for possible public instance methods as well
            // as constructors. Binding still prefers an actual override.
            if matches!(site.kind, UseKind::Call | UseKind::MethodRef)
                && !result.contains("java.lang.Object")
                && (ty.is_some() || site.receiver == Expr::Unqualified)
                && incoming::object_method(
                    &site.name,
                    (site.kind != UseKind::MethodRef).then_some(site.args.len()),
                    db.release(id.file),
                )
            {
                result.insert("java.lang.Object".into());
            }
            if let Some(method) = r.api_method(id, db.release(id.file)) {
                if let Some(ref raw_ty) = ty {
                    let raw_base = raw_ty.split(['<', '[']).next().unwrap_or(raw_ty);
                    let qualified_base = if raw_base.contains('.') {
                        Some(raw_base.to_owned())
                    } else {
                        qualify(catalog, unit, raw_base).into_iter().next()
                    };
                    if let Some(base_fqn) = qualified_base {
                        incoming::sdk_path(
                            &mut result,
                            &base_fqn,
                            &method.owner,
                            db.release(id.file),
                            budget,
                        )?;
                    }
                }
                result.insert(method.owner);
            }
            if let Some(ty) = ty {
                let base = ty.split(['<', '[']).next().unwrap_or(&ty);
                let resolved_owner = match db.types_named(base) {
                    [owner] => Some(*owner),
                    [] if !base.contains('.') => {
                        match db.types_named(&format!("java.lang.{base}")) {
                            [owner] => Some(*owner),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some(owner) = resolved_owner {
                    if site.kind == UseKind::New {
                        constructors.insert(owner);
                    } else if r.definition(id).is_none() {
                        if site.kind == UseKind::Value {
                            result.extend(
                                db.unit(owner.file)
                                    .binary_inners
                                    .iter()
                                    .filter(|name| {
                                        name.rsplit('.').next() == Some(site.name.as_str())
                                    })
                                    .cloned(),
                            );
                        }
                        owners.insert(owner);
                    }
                } else {
                    // The declared type of a field or result is resolved in
                    // the declaring unit. For example System.out inherits its
                    // java.io.* import from System.java, not the user's file.
                    let origin = if let Expr::Ref(start) = site.receiver {
                        db.reference_at(id.file, start)
                            .and_then(|receiver| r.definition(receiver))
                            .map(|d| db.unit(d.symbol.file))
                    } else {
                        None
                    };
                    result.extend(qualify(catalog, origin.unwrap_or(unit), base));
                }
            } else if site.receiver == Expr::Unqualified {
                if site.kind == UseKind::Call
                    && unit.lang == rivo_syntax::Lang::Java
                    && r.definition(id).is_none()
                {
                    // An unqualified method can belong to a parent of
                    // the enclosing class, before any static import.
                    let mut scope = site.owner();
                    while let Some(class) = unit.enclosing_type(scope) {
                        if !owners.insert(SymbolId {
                            file: id.file,
                            local: class as u32,
                        }) || owners.len() >= super::MAX_CLASSES
                        {
                            break;
                        }
                        scope = unit.symbols[class].owner.filter(|i| (*i as usize) < class);
                    }
                }
                for import in &unit.imports {
                    if import.is_static
                        && let Some((owner, name)) = import.path.rsplit_once('.')
                        && (name == "*" || name == site.name)
                        && catalog.get(owner).is_some()
                    {
                        result.insert(owner.into());
                    }
                }
            }
            if result.len() >= super::MAX_CLASSES {
                break;
            }
        }
        // Resolve parents in the declaring unit, including intermediate
        // project classes. A nested class in an attached source archive
        // is loaded through its enclosing file and then resolved by name.
        // Walk the union once even if many sites use the same receiver.
        let mut visited = BTreeSet::new();
        while let Some(owner) = owners.pop_first() {
            budget.check()?;
            if result.len() >= super::MAX_CLASSES || visited.len() >= super::MAX_CLASSES {
                break;
            }
            if !visited.insert(owner) {
                continue;
            }
            for parent in &db.symbol(owner).parents {
                let name = r.type_name(owner, parent);
                if let [id] = db.types_named(&name) {
                    owners.insert(*id);
                } else if catalog.location(&name).is_some() {
                    result.insert(name);
                } else {
                    for full in qualify(catalog, db.unit(owner.file), &name) {
                        if let [id] = db.types_named(&full) {
                            owners.insert(*id);
                        } else {
                            result.insert(full);
                        }
                    }
                }
            }
        }
        let mut seen = BTreeSet::new();
        while let Some(owner) = constructors.pop_first() {
            budget.check()?;
            if !seen.insert(owner) {
                continue;
            }
            if seen.len() > super::MAX_CLASSES || result.len() >= super::MAX_CLASSES {
                break;
            }
            result.insert("java.lang.Object".to_owned());
            for parent in &db.symbol(owner).parents {
                let name = r.type_name(owner, parent);
                for full in qualify(catalog, db.unit(owner.file), &name) {
                    if let [ty] = db.types_named(&full) {
                        if db.symbol(*ty).kind == Kind::Class {
                            constructors.insert(*ty);
                        }
                    } else {
                        result.insert(full);
                    }
                }
            }
        }
        Ok(result)
    }
}
