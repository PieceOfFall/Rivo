use super::{Origin, Registry, valid};
use crate::{
    annotations::{entries, imported, literal, short},
    spring::beans::spring,
};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::Annotation;
use std::collections::BTreeMap;

pub(super) type Lookup<'a> = dyn Fn(Option<&rivo_syntax::Unit>, &str) -> Option<String> + 'a;

pub(super) struct Scope<'a> {
    pub resolver: Resolver<'a>,
    pub library: &'a Lookup<'a>,
}

impl Scope<'_> {
    pub fn literal_class(&self, id: SymbolId, expr: &str) -> Option<String> {
        if let Some(name) = literal(expr) {
            return Some(name.into_owned());
        }
        let name = expr
            .strip_suffix(".class")
            .or_else(|| expr.strip_suffix("::class"))?
            .trim();
        if !valid(name) {
            return None;
        }
        let resolved = self.resolver.type_name(id, name);
        let db = self.resolver.db;
        // The assignment type model abbreviates java.lang. Boot, however,
        // matches class conditions against canonical classpath entries.
        if !resolved.contains('.') && db.types_named(&resolved).is_empty() {
            if name.starts_with("java.lang.") {
                return Some(name.into());
            }
            if let Some(external) = (self.library)(Some(db.unit(id.file)), &resolved) {
                return Some(external);
            }
        }
        Some(resolved)
    }
}

pub(super) fn boot_name<'a>(
    db: &'a Snapshot,
    id: SymbolId,
    attr: &'a Annotation,
) -> Option<&'a str> {
    let unit = db.unit(id.file);
    spring(unit, attr).then(|| short(imported(unit, &attr.name)))
}
fn application(db: &Snapshot, id: SymbolId) -> bool {
    db.symbol(id).annotations.iter().any(|a| {
        matches!(
            boot_name(db, id, a),
            Some("SpringBootApplication" | "EnableAutoConfiguration")
        )
    })
}

impl Registry {
    pub(super) fn source(
        &mut self,
        db: &Snapshot,
        selected: Option<&str>,
        r: &Scope<'_>,
        budget: &Budget,
    ) -> Result<Option<String>> {
        let mut apps = BTreeMap::new();
        let mut imports = Vec::new();
        for id in db.symbols() {
            if id.local % 256 == 0 {
                budget.check()?;
            }
            let symbol = db.symbol(id);
            if !symbol.kind.is_type() || symbol.annotations.is_empty() {
                continue;
            }
            if application(db, id) {
                apps.insert(db.fqn(id), id);
            }
            if symbol
                .annotations
                .iter()
                .any(|a| boot_name(db, id, a) == Some("ImportAutoConfiguration"))
            {
                imports.push(id);
            }
            ensure!(
                apps.len() + imports.len() <= 4096,
                "Too many Boot entry points"
            );
        }
        let selected = if let Some(name) = selected {
            ensure!(
                apps.contains_key(name),
                "No Spring Boot application named {name}"
            );
            Some(name.to_owned())
        } else if apps.len() == 1 {
            apps.keys().next().cloned()
        } else {
            if apps.len() > 1 {
                self.warn("Multiple Boot applications. Select application to apply entry-point imports and exclusions");
            }
            None
        };
        if let Some(name) = &selected {
            let id = apps[name];
            for attr in &db.symbol(id).annotations {
                if let Some(kind @ ("SpringBootApplication" | "EnableAutoConfiguration")) =
                    boot_name(db, id, attr)
                {
                    self.annotation(
                        r,
                        db,
                        id,
                        attr,
                        if kind == "SpringBootApplication" {
                            "SpringBootApplication"
                        } else {
                            "EnableAutoConfiguration"
                        },
                        true,
                    )?;
                }
            }
        }
        for id in imports {
            budget.check()?;
            if application(db, id) && selected.as_deref() != Some(&db.fqn(id)) {
                continue;
            }
            for attr in &db.symbol(id).annotations {
                if boot_name(db, id, attr) == Some("ImportAutoConfiguration") {
                    self.annotation(r, db, id, attr, "ImportAutoConfiguration", false)?;
                    self.annotation(r, db, id, attr, "ImportAutoConfiguration", true)?;
                }
            }
        }
        Ok(selected)
    }

    fn annotation(
        &mut self,
        r: &Scope<'_>,
        db: &Snapshot,
        id: SymbolId,
        attr: &Annotation,
        kind: &'static str,
        exclude: bool,
    ) -> Result<()> {
        let keys = if exclude {
            ["exclude", "excludeName"]
        } else {
            ["value", "classes"]
        };
        for raw in entries(attr, &keys) {
            if let Some(class) = r.literal_class(id, raw) {
                self.register(
                    &class,
                    Origin::new(kind, db.path(id.file), attr.at.line as usize),
                    exclude,
                )?;
            } else {
                self.warn("Some annotation arguments require runtime evaluation");
            }
        }
        Ok(())
    }
}
