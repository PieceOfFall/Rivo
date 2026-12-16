use super::{Index, placeholders};
use crate::{
    annotations::{entries, first, short, strings},
    spring::beans::spring,
};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::{Annotation, Kind};
use serde_json::json;

fn joined(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{}.{name}", prefix.trim_end_matches('.'))
    }
}

fn bind_properties(
    db: &Snapshot,
    index: &mut Index,
    owner: SymbolId,
    prefix: String,
    budget: &Budget,
) -> Result<()> {
    let mut pending = vec![(owner, prefix, vec![owner])];
    let mut count = 0;
    let resolver = Resolver::new(db);
    while let Some((id, prefix, seen)) = pending.pop() {
        budget.check()?;
        count += 1;
        ensure!(
            count <= 1024 && seen.len() <= 16,
            "Configuration class nesting limit exceeded"
        );
        let unit = db.unit(id.file);
        for (local, member) in unit.symbols.iter().enumerate() {
            if member.owner != Some(id.local)
                || member.has_flag("static")
                || member.has_flag("transient")
            {
                continue;
            }
            let field = SymbolId {
                file: id.file,
                local: local as u32,
            };
            if member.kind == Kind::Method
                && member.has_flag("public")
                && member.params.len() == 1
                && let Some(name) = member.name.strip_prefix("set").filter(|n| !n.is_empty())
            {
                let name = crate::java_beans::decapitalize(name);
                index.add(
                    &joined(&prefix, &name),
                    json!({"kind":"ConfigurationProperties",
                    "symbol":db.signature(field),"root":db.fqn(owner),"filePath":db.path(id.file),
                    "parameter":member.params[0].name,"line":member.at.line}),
                    false,
                )?;
                continue;
            }
            if member.kind != Kind::Field {
                continue;
            }
            let property = joined(&prefix, &member.name);
            if let Some(nested) = resolver.declared_type(field)
                && db.symbol(nested).kind == Kind::Class
                && !seen.contains(&nested)
            {
                let mut next = seen.clone();
                next.push(nested);
                pending.push((nested, property, next));
            } else {
                index.add(
                    &property,
                    json!({"kind":"ConfigurationProperties","symbol":db.signature(field),
                    "root":db.fqn(owner),"filePath":db.path(id.file),"line":member.at.line}),
                    false,
                )?;
            }
        }
    }
    Ok(())
}

fn value(
    db: &Snapshot,
    index: &mut Index,
    id: SymbolId,
    a: &Annotation,
    param: Option<&str>,
) -> Result<()> {
    for raw in entries(a, &["value"]) {
        for (key, default) in placeholders(raw) {
            index.add(
                key,
                json!({"kind":"Value","symbol":db.signature(id),"parameter":param,
                "hasDefault":default,"filePath":db.path(id.file),"line":a.at.line}),
                false,
            )?;
        }
    }
    Ok(())
}

pub(super) fn collect(db: &Snapshot, index: &mut Index, budget: &Budget) -> Result<()> {
    let r = Resolver::new(db);
    for id in db.symbols() {
        budget.check()?;
        let unit = db.unit(id.file);
        let s = db.symbol(id);
        for a in &s.annotations {
            if !spring(unit, a) {
                continue;
            }
            match short(&a.name) {
                "Value" => value(db, index, id, a, None)?,
                "ConfigurationProperties" => {
                    let owner = if s.kind.is_type() {
                        Some(id)
                    } else {
                        r.declared_type(id)
                    };
                    if let Some(owner) = owner {
                        let prefix = first(a, &["prefix", "value"]).unwrap_or_default();
                        bind_properties(db, index, owner, prefix, budget)?;
                    }
                }
                "ConditionalOnProperty" => {
                    let prefix = first(a, &["prefix"]).unwrap_or_default();
                    for name in strings(a, &["name", "value"]) {
                        index.add(
                            &joined(&prefix, &name),
                            json!({"kind":"ConditionalOnProperty","symbol":db.signature(id),
                            "filePath":db.path(id.file),"line":a.at.line}),
                            false,
                        )?;
                    }
                }
                _ => {}
            }
        }
        for param in &s.params {
            for a in unit.parameter_annotations(param) {
                // A Kotlin primary constructor property appears both as a
                // parameter and a field. Count the annotation once at its field.
                if s.kind.is_type()
                    && unit.symbols.iter().any(|f| {
                        f.kind == Kind::Field
                            && f.owner == Some(id.local)
                            && f.at.start == param.at.start
                            && f.annotations.iter().any(|v| v.at.start == a.at.start)
                    })
                {
                    continue;
                }
                if short(&a.name) == "Value" && spring(unit, a) {
                    value(db, index, id, a, Some(&param.name))?;
                }
            }
        }
    }
    Ok(())
}
