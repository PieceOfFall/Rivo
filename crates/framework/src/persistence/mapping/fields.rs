use super::{Entity, JPA, PLUS};
use crate::annotations::{entries, first, known, split};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::{Annotation, Kind, Symbol, Unit};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Fields {
    pub columns: Vec<Value>,
    pub relations: Vec<Value>,
}
impl Fields {
    pub fn matches(&self, name: &str) -> bool {
        self.columns.iter().chain(&self.relations).any(|v| {
            ["column", "joinColumn"]
                .iter()
                .any(|k| v[k].as_str().is_some_and(|s| s.eq_ignore_ascii_case(name)))
        })
    }
}

fn attr<'a>(unit: &Unit, s: &'a Symbol, key: &str, plus: bool) -> Option<&'a Annotation> {
    s.annotated(key)
        .filter(|a| known(unit, &a.name, if plus { PLUS } else { JPA }))
}

fn target(r: &Resolver<'_>, id: SymbolId, s: &Symbol, relation: &Annotation) -> String {
    if let Some(value) = entries(relation, &["targetEntity"]).next() {
        let ty = value.trim_end_matches("::class").trim_end_matches(".class");
        return r.type_name(id, ty);
    }
    let ty = s.ty.trim_end_matches('?');
    let elem = ty
        .split_once('<')
        .and_then(|(_, args)| args.strip_suffix('>'))
        .and_then(|args| split(args, ',').last())
        .unwrap_or(ty);
    r.type_name(id, elem.trim_start_matches("? extends "))
}

pub(super) fn members(db: &Snapshot, id: SymbolId) -> impl Iterator<Item = (SymbolId, &Symbol)> {
    db.unit(id.file)
        .symbols
        .iter()
        .enumerate()
        .filter(move |(_, s)| s.owner == Some(id.local))
        .map(move |(local, s)| {
            (
                SymbolId {
                    file: id.file,
                    local: local as u32,
                },
                s,
            )
        })
}

fn property_access(s: &Symbol) -> Option<bool> {
    let value = entries(s.annotated("Access")?, &["value"]).next()?;
    match value.rsplit('.').next()? {
        "PROPERTY" => Some(true),
        "FIELD" => Some(false),
        _ => None,
    }
}

pub(super) fn collect(
    db: &Snapshot,
    r: &Resolver<'_>,
    entity: &Entity,
    budget: &Budget,
) -> Result<Fields> {
    let mut result = Fields::default();
    let mut pending = vec![entity.id];
    let mut visited = BTreeSet::new();
    let mut properties = BTreeSet::new();
    let mut hierarchy = Vec::new();
    while let Some(class) = pending.pop() {
        budget.check()?;
        if !visited.insert(class) {
            continue;
        }
        ensure!(visited.len() <= 64, "Too many mapped ancestors");
        hierarchy.push(class);
        for parent in &db.symbol(class).parents {
            let name = r.type_name(class, parent);
            if let [id] = db.types_named(&name)
                && db.symbol(*id).kind == Kind::Class
                && (entity.plus || db.symbol(*id).annotated("MappedSuperclass").is_some())
            {
                pending.push(*id);
            }
        }
    }
    let default_property = !entity.plus
        && hierarchy
            .iter()
            .flat_map(|id| members(db, *id))
            .find(|(_, s)| s.annotated("Id").is_some() || s.annotated("EmbeddedId").is_some())
            .is_some_and(|(_, s)| s.kind == Kind::Method);
    for class in hierarchy {
        let unit = db.unit(class.file);
        let owner = db.fqn(class);
        let getter = !entity.plus && property_access(db.symbol(class)).unwrap_or(default_property);
        // Explicit member access overrides the class default for that property.
        let candidates =
            members(db, class).filter(|(_, s)| s.kind == Kind::Field || s.kind == Kind::Method);
        let (overrides, defaults): (Vec<_>, Vec<_>) =
            candidates.partition(|(_, s)| !entity.plus && s.annotated("Access").is_some());
        for (id, s) in overrides.into_iter().chain(defaults) {
            let property = if !entity.plus && property_access(s).unwrap_or(getter) {
                let Some(name) = crate::java_beans::property(s) else {
                    continue;
                };
                name
            } else if s.kind == Kind::Field && !s.has_flag("static") && !s.has_flag("transient") {
                s.name.clone()
            } else {
                continue;
            };
            if !properties.insert(property.clone()) {
                continue;
            }
            budget.check()?;
            ensure!(properties.len() <= 4096, "Too many persistent fields");
            let mapped = |key| attr(unit, s, key, entity.plus);
            let mut item = json!({"property":property,"declaredBy":owner,"type":s.ty,
                "filePath":db.path(id.file),"line":s.at.line});
            if entity.plus {
                let field = mapped("TableField");
                if field.is_some_and(|a| entries(a, &["exist"]).any(|t| t == "false")) {
                    continue;
                }
                let key = mapped("TableId");
                item["column"] = json!(key.or(field).and_then(|a| first(a, &["value"])));
                item["id"] = json!(key.is_some());
                item["generated"] =
                    json!(key.is_some_and(|a| entries(a, &["type"]).any(|v| v.ends_with(".AUTO"))));
            } else {
                if mapped("Transient").is_some() {
                    continue;
                }
                if let Some((kind, relation)) = ["ManyToOne", "OneToMany", "OneToOne", "ManyToMany"]
                    .into_iter()
                    .find_map(|k| mapped(k).map(|a| (k, a)))
                {
                    item["kind"] = json!(kind);
                    item["target"] = json!(target(r, id, s, relation));
                    item["mappedBy"] = json!(first(relation, &["mappedBy"]));
                    item["joinColumn"] =
                        json!(mapped("JoinColumn").and_then(|a| first(a, &["name"])));
                    item["joinTable"] =
                        json!(mapped("JoinTable").and_then(|a| first(a, &["name"])));
                    result.relations.push(item);
                    continue;
                }
                item["column"] = json!(mapped("Column").and_then(|a| first(a, &["name"])));
                item["id"] = json!(mapped("Id").is_some() || mapped("EmbeddedId").is_some());
                item["generated"] = json!(mapped("GeneratedValue").is_some());
            }
            result.columns.push(item);
        }
    }
    Ok(result)
}
