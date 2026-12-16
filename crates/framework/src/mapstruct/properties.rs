//! JavaBean properties backed by a public field, a source accessor, or
//! a Lombok method. Ambiguous inherited/overloaded writers stay ambiguous.
use crate::java_beans::decapitalize;
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId, lombok::Role};
use rivo_syntax::Kind;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Via {
    Field,
    Getter,
    Setter,
    Lombok(Role),
    Parameter,
}

impl Via {
    fn rank(self) -> usize {
        match self {
            Self::Getter | Self::Setter => 3,
            Self::Lombok(_) => 2,
            Self::Field => 1,
            Self::Parameter => 0,
        }
    }
    /// The Java identifier and its bean property may differ, as in
    /// getURL(), isEnabled() or a boolean field named isEnabled.
    pub(super) fn property(self, db: &Snapshot, id: SymbolId, proposed: &str) -> Option<String> {
        let name = match self {
            Self::Field | Self::Parameter => return Some(proposed.to_owned()),
            Self::Lombok(role) => {
                db.lombok_members_named(id, proposed)
                    .into_iter()
                    .find(|m| m.role == role)?
                    .name
            }
            _ => proposed.to_owned(),
        };
        let key = match self {
            Self::Getter | Self::Lombok(Role::Getter) => {
                name.strip_prefix("get").or_else(|| {
                    name.strip_prefix("is").filter(|_| {
                        matches!(
                            db.symbol(id).ty.as_str(),
                            "boolean" | "Boolean" | "java.lang.Boolean"
                        )
                    })
                })?
            }
            Self::Lombok(Role::BuilderSetter) => name.as_str(),
            _ => name.strip_prefix("set")?,
        };
        (!key.is_empty()).then(|| decapitalize(key))
    }
}

#[derive(Clone, Debug)]
pub(super) struct Property {
    pub id: SymbolId,
    pub via: Via,
    pub next: Option<SymbolId>,
}

#[derive(Default)]
pub(super) struct Catalog {
    members: BTreeMap<(SymbolId, bool), BTreeMap<String, Option<Property>>>,
}

impl Catalog {
    pub fn list<'a>(
        &'a mut self,
        r: &Resolver<'_>,
        class: SymbolId,
        read: bool,
        budget: &Budget,
    ) -> Result<&'a BTreeMap<String, Option<Property>>> {
        let db = r.db;
        let map = match self.members.entry((class, read)) {
            std::collections::btree_map::Entry::Occupied(row) => return Ok(row.into_mut()),
            std::collections::btree_map::Entry::Vacant(entry) => entry.insert(BTreeMap::new()),
        };
        let mut owners = vec![class];
        for fqn in r.assignable_types(&db.fqn(class)) {
            if let [parent] = db.types_named(&fqn)
                && *parent != class
            {
                owners.push(*parent);
            }
        }
        let mut own = std::collections::BTreeSet::new();
        for owner in owners {
            budget.check()?;
            let src = db.unit(owner.file);
            for (n, item) in src.symbols.iter().enumerate() {
                if n % 128 == 0 {
                    budget.check()?;
                }
                if item.owner != Some(owner.local) || item.has_flag("static") {
                    continue;
                }
                let id = SymbolId {
                    file: owner.file,
                    local: n as u32,
                };
                let mut add = |via: Via, raw: &str| {
                    let Some(key) = via.property(db, id, &item.name) else {
                        return;
                    };
                    if owner != class && own.contains(&key) {
                        return;
                    }
                    if owner == class {
                        own.insert(key.clone());
                    }
                    let next = source_type(r, id, raw);
                    let prop = Property { id, via, next };
                    match map.entry(key) {
                        std::collections::btree_map::Entry::Vacant(e) => {
                            e.insert(Some(prop));
                        }
                        std::collections::btree_map::Entry::Occupied(mut e) => {
                            if let Some(previous) = e.get() {
                                if via.rank() > previous.via.rank() {
                                    e.insert(Some(prop));
                                } else if via.rank() == previous.via.rank() && id != previous.id {
                                    e.insert(None);
                                }
                            }
                        }
                    }
                };
                match item.kind {
                    Kind::Field => {
                        if item.has_flag("public") && (read || !item.has_flag("final")) {
                            add(Via::Field, &item.ty);
                        }
                        for generated in db.lombok_members(id) {
                            if matches!(
                                (read, generated.role),
                                (true, Role::Getter) | (false, Role::Setter | Role::BuilderSetter)
                            ) {
                                add(Via::Lombok(generated.role), &item.ty);
                            }
                        }
                    }
                    Kind::Method
                        if item.has_flag("public") || db.symbol(owner).kind == Kind::Interface =>
                    {
                        if read
                            && item.params.is_empty()
                            && !matches!(item.ty.as_str(), "" | "void")
                        {
                            add(Via::Getter, &item.ty);
                        } else if !read && let [p] = item.params.as_slice() {
                            add(Via::Setter, &p.ty);
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(map)
    }
}

pub(super) fn source_type(r: &Resolver<'_>, context: SymbolId, raw: &str) -> Option<SymbolId> {
    if raw.ends_with("[]") {
        return None;
    }
    let ty = r.type_name(context, raw);
    if let [class] = r.db.types_named(&ty) {
        Some(*class)
    } else {
        None
    }
}
