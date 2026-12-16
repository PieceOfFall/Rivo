//! ReflectionTestUtils resolves a setter or getter from the target object,
//! an explicit method name or a bean property. A string by itself is not
//! evidence that a method in another class is used.
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{RefId, Resolver, SymbolId};
use rivo_syntax::{LookupSite, Unit, UseKind};

const HELPER: &str = "org.springframework.test.util.ReflectionTestUtils";

fn spring_import(unit: &Unit, qualifier: Option<&str>, operation: &str) -> bool {
    match qualifier {
        Some(HELPER) => true,
        Some("ReflectionTestUtils") => {
            unit.package == "org.springframework.test.util"
                || unit
                    .imports
                    .iter()
                    .any(|i| matches!(i.path.as_str(), HELPER | "org.springframework.test.util.*"))
        }
        None => unit.imports.iter().any(|i| {
            i.is_static
                && i.path.rsplit_once('.').is_some_and(|(owner, name)| {
                    owner == HELPER && (name == operation || name == "*")
                })
        }),
        _ => false,
    }
}

fn helper(r: &mut Resolver<'_>, site: RefId, qualifier: Option<&str>, operation: &str) -> bool {
    let db = r.db;
    let unit = db.unit(site.file);
    if !spring_import(unit, qualifier, operation) {
        return false;
    }
    if let Some(target) = r.definition(site) {
        return db
            .owner_type(target.symbol)
            .is_some_and(|owner| db.fqn(owner) == HELPER);
    }
    true
}

pub(super) fn invoked(r: &mut Resolver<'_>, method: SymbolId, budget: &Budget) -> Result<bool> {
    let db = r.db;
    let declaration = db.symbol(method);
    let (operation, prefix) = match declaration.params.len() {
        0 => ("invokeGetterMethod", "get"),
        1 => ("invokeSetterMethod", "set"),
        _ => return Ok(false),
    };
    let Some(owner) = db.owner_type(method) else {
        return Ok(false);
    };
    for (index, &site) in db.references_named(operation).iter().enumerate() {
        if index % 128 == 0 {
            budget.check()?;
        }
        let Some(LookupSite::Accessor {
            qualifier,
            name,
            parameter,
        }) = db.unit(site.file).lookup_site(site.local)
        else {
            continue;
        };
        let spelled = &declaration.name;
        if name != spelled {
            let Some(tail) = spelled.strip_prefix(prefix) else {
                continue;
            };
            let Some(first) = name.chars().next() else {
                continue;
            };
            if !tail
                .chars()
                .eq(first.to_uppercase().chain(name[first.len_utf8()..].chars()))
            {
                continue;
            }
        }
        if db.reference(site).kind != UseKind::Call
            || !helper(r, site, qualifier.as_deref(), operation)
        {
            continue;
        }
        let (_, args) = r.call_types(site);
        let Some(ty) = args.first().and_then(|t| t.as_deref()) else {
            continue;
        };
        let raw = ty.split('<').next().unwrap_or(ty);
        let class = db.fqn(owner);
        if raw != class && !r.assignable_types(raw).contains(&class) {
            continue;
        }
        if let Some(parameter) = parameter
            && let Some(known) = r.lookup_parameter(site, parameter)
            && r.erased_parameters(method) != [known]
        {
            continue;
        }
        return Ok(true);
    }
    Ok(false)
}
