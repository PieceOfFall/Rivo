use super::{Dependency, Spring};
use crate::annotations::{first, imported, known, short, strings};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::{Annotation, Kind, Symbol, Unit};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bean {
    #[serde(skip)]
    pub id: SymbolId,
    pub name: String,
    pub aliases: Vec<String>,
    #[serde(rename = "type")]
    pub ty: String,
    pub assignable_to: Vec<String>,
    pub origin: String,
    pub symbol: String,
    pub file_path: String,
    pub line: u32,
    pub column: u32,
    pub primary: bool,
    pub profiles: Vec<String>,
    pub qualifiers: Vec<String>,
    pub scope: Option<String>,
    pub conditions: Vec<String>,
    pub dependencies: Vec<Dependency>,
}

impl Bean {
    pub fn named(&self, s: &str) -> bool {
        self.name == s || self.aliases.iter().any(|a| a == s)
    }
    pub fn has_type(&self, ty: &str) -> bool {
        self.assignable_to.iter().any(|s| s == ty || short(s) == ty)
    }
}

pub(super) fn spring(unit: &Unit, a: &Annotation) -> bool {
    known(
        unit,
        &a.name,
        &[
            "org.springframework.",
            "jakarta.inject.",
            "javax.inject.",
            "jakarta.annotation.",
            "javax.annotation.",
        ],
    )
}

fn direct(unit: &Unit, a: &Annotation) -> bool {
    let name = short(imported(unit, &a.name));
    match name {
        "Component"
        | "Controller"
        | "RestController"
        | "Service"
        | "Repository"
        | "Configuration"
        | "SpringBootApplication"
        | "SpringBootConfiguration"
        | "ControllerAdvice"
        | "RestControllerAdvice"
        | "AutoConfiguration"
        | "TestConfiguration"
        | "Named"
        | "ManagedBean"
        | "FeignClient" => spring(unit, a),
        "Mapper" if crate::mapstruct::rules::is(unit, &a.name, "Mapper") => {
            first(a, &["componentModel"]).as_deref() == Some("spring")
                || crate::annotations::arguments(a).any(|(k, v)| {
                    k == "componentModel"
                        && matches!(
                            v,
                            "MappingConstants.ComponentModel.SPRING"
                                | "org.mapstruct.MappingConstants.ComponentModel.SPRING"
                        )
                })
        }
        "Mapper" => known(unit, &a.name, &["org.apache.ibatis."]),
        _ => false,
    }
}

fn stereotype<'a>(
    r: &Resolver<'_>,
    id: SymbolId,
    memo: &mut BTreeMap<SymbolId, bool>,
    active: &mut HashSet<SymbolId>,
    s: &'a Symbol,
) -> Option<&'a Annotation> {
    let unit = r.db.unit(id.file);
    s.annotations.iter().find(|a| {
        let ty = r.type_name(id, &a.name);
        let [custom] = r.db.types_named(&ty) else {
            return direct(unit, a);
        };
        let decl = r.db.symbol(*custom);
        if decl.kind != Kind::Annotation {
            return false;
        }
        if let Some(found) = memo.get(custom) {
            return *found;
        }
        if active.len() >= 12 || !active.insert(*custom) {
            return false;
        }
        let ok = stereotype(r, *custom, memo, active, decl).is_some();
        active.remove(custom);
        memo.insert(*custom, ok);
        ok
    })
}

fn mapper_scans(db: &Snapshot, budget: &Budget) -> Result<Vec<globset::GlobMatcher>> {
    let mut patterns = Vec::new();
    for (n, id) in db.symbols().enumerate() {
        if n % 512 == 0 {
            budget.check()?;
        }
        let s = db.symbol(id);
        if !s.kind.is_type() {
            continue;
        }
        let Some(a) = s.annotated("MapperScan") else {
            continue;
        };
        if !known(db.unit(id.file), &a.name, &["org.mybatis.spring."]) {
            continue;
        }
        let mut pkgs = strings(a, &["value", "basePackages"]);
        if a.args.is_empty() {
            pkgs.push(db.unit(id.file).package.clone());
        }
        for pkg in pkgs {
            if pkg.is_empty()
                || pkg.len() > 512
                || !pkg
                    .chars()
                    .all(|c| c.is_alphanumeric() || "*._$".contains(c))
            {
                continue;
            }
            ensure!(patterns.len() < 1024, "Too many mapper scans");
            let pattern = format!("{}/**", pkg.replace('.', "/"));
            patterns.push(
                globset::GlobBuilder::new(&pattern)
                    .literal_separator(true)
                    .build()?
                    .compile_matcher(),
            );
        }
    }
    Ok(patterns)
}

fn repository(s: &Symbol) -> bool {
    s.kind == Kind::Interface
        && s.parents.iter().any(|p| {
            matches!(
                short(p.split('<').next().unwrap_or(p)),
                "Repository"
                    | "CrudRepository"
                    | "JpaRepository"
                    | "PagingAndSortingRepository"
                    | "MongoRepository"
                    | "ReactiveCrudRepository"
                    | "ListCrudRepository"
            )
        })
        && s.annotated("NoRepositoryBean").is_none()
}

impl Spring {
    pub fn discover(db: &Snapshot, budget: &Budget) -> Result<Self> {
        let r = Resolver::new(db);
        let scans = mapper_scans(db, budget)?;
        let mut model = Spring::default();
        let mut memo = BTreeMap::new();
        let mut active = HashSet::new();
        for (n, id) in db.symbols().enumerate() {
            if n % 256 == 0 {
                budget.check()?;
            }
            let s = db.symbol(id);
            if !(s.kind.is_type() || s.kind == Kind::Method) || s.kind == Kind::Annotation {
                continue;
            }
            let unit = db.unit(id.file);
            let (origin, mut names, ty) = if s.kind == Kind::Method {
                let Some(attr) = s.annotated("Bean").filter(|a| spring(unit, a)) else {
                    continue;
                };
                if s.ty.is_empty() || s.ty == "void" {
                    continue;
                }
                (
                    "Bean",
                    strings(attr, &["value", "name"]),
                    r.type_name(id, &s.ty),
                )
            } else if let Some(a) = s
                .annotated("Mapper")
                .filter(|a| crate::mapstruct::rules::is(unit, &a.name, "Mapper"))
            {
                if !direct(unit, a) {
                    continue;
                }
                let generated = first(a, &["implementationName"])
                    .unwrap_or_else(|| "<CLASS_NAME>Impl".to_owned())
                    .replace("<CLASS_NAME>", &s.name);
                (
                    "MapStruct",
                    vec![crate::java_beans::decapitalize(&generated)],
                    db.fqn(id),
                )
            } else if let Some(a) = stereotype(&r, id, &mut memo, &mut active, s) {
                let origin = short(imported(unit, &a.name));
                let names = if origin == "FeignClient" {
                    vec![db.fqn(id)]
                } else {
                    strings(a, &["value", "name"])
                };
                (origin, names, db.fqn(id))
            } else if s.kind == Kind::Interface
                && scans
                    .iter()
                    .any(|p| p.is_match(db.fqn(id).replace('.', "/")))
            {
                ("MapperScan", vec![], db.fqn(id))
            } else if repository(s) {
                ("SpringData", vec![], db.fqn(id))
            } else {
                continue;
            };
            if (s.kind == Kind::Interface || s.has_flag("abstract"))
                && !matches!(
                    origin,
                    "Mapper" | "MapStruct" | "MapperScan" | "SpringData" | "FeignClient"
                )
            {
                continue;
            }
            names.retain(|n| !n.is_empty());
            let mut names = names.into_iter();
            let name = names.next().unwrap_or_else(|| {
                if origin == "Bean" {
                    s.name.clone()
                } else {
                    crate::java_beans::decapitalize(&s.name)
                }
            });
            let mut profiles = Vec::new();
            let mut qualifiers = Vec::new();
            let mut conditions = Vec::new();
            let inherited = db
                .owner_type(id)
                .filter(|_| s.kind == Kind::Method)
                .into_iter()
                .flat_map(|id| &db.symbol(id).annotations);
            for a in s.annotations.iter().chain(inherited) {
                match short(&a.name) {
                    "Profile" => profiles.extend(strings(a, &["value"])),
                    "Qualifier" | "Named" => qualifiers.extend(strings(a, &["value"])),
                    n if n.starts_with("Conditional") => conditions.push(n.to_owned()),
                    _ => {}
                }
            }
            ensure!(model.beans.len() < 50_000, "Too many source beans");
            let assignable_to = r.assignable_types(&ty);
            model.beans.push(Bean {
                id,
                name,
                aliases: names.collect(),
                ty,
                assignable_to,
                origin: origin.into(),
                symbol: db.signature(id),
                file_path: db.path(id.file).into(),
                line: s.at.line,
                column: s.at.column,
                primary: s.annotated("Primary").is_some(),
                profiles,
                qualifiers,
                scope: s
                    .annotated("Scope")
                    .and_then(|a| first(a, &["value", "scopeName"])),
                conditions,
                dependencies: Vec::new(),
            });
        }
        model
            .beans
            .sort_by(|a, b| (&a.name, &a.symbol).cmp(&(&b.name, &b.symbol)));
        for (pos, bean) in model.beans.iter().enumerate() {
            model.declarations.insert(bean.id, pos);
            for ty in &bean.assignable_to {
                model.by_type.entry(ty.clone()).or_default().push(pos);
            }
        }
        model.bind(&r, budget)?;
        model.scan_routes(&r, budget)?;
        Ok(model)
    }
}
