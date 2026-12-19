//! Java9ModuleEntryPoint reads one descriptor for the source set. Light
//! modules created from a manifest have no exports or service entries.
use super::{Resolver, Role};
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_core::Budget;
use rivo_syntax::Kind;
use std::path::Path;

fn descriptor(r: &Resolver<'_>, cp: &CheckClasspath, file: u32) -> Option<u32> {
    let path = Path::new(r.db.path(file));
    let module = cp.model().module_for(path)?;
    let roots = if module.is_test_path(path) {
        &module.tests
    } else {
        &module.sources
    };
    let mut candidates = roots.iter().filter_map(|root| {
        let path = match root.as_str() {
            "" | "." => "module-info.java".to_owned(),
            _ => format!("{}/module-info.java", root.trim_end_matches('/')),
        };
        r.db.file(&path).ok()
    });
    let first = candidates.next()?;
    candidates.all(|id| id == first).then_some(first)
}

pub(super) fn mark(
    r: &Resolver<'_>,
    cp: &CheckClasspath,
    file: u32,
    roles: &mut [Role],
    budget: &Budget,
) -> Result<()> {
    let Some(descriptor) = descriptor(r, cp, file) else {
        return Ok(());
    };
    let Some(module) = &r.db.unit(descriptor).module else {
        return Ok(());
    };
    let unit = r.db.unit(file);
    // Owners precede their children. Compute the full visibility chain
    // before marking service classes, whose nested types are not exported.
    if module.exports.contains(&unit.package) {
        for (i, s) in unit.symbols.iter().enumerate() {
            if !s.kind.is_type() || s.is_anonymous() || unit.is_local_type(i as u32) {
                continue;
            }
            let owner = s.owner.map(|n| n as usize);
            let implicit = owner.is_some_and(|n| {
                matches!(unit.symbols[n].kind, Kind::Interface | Kind::Annotation)
            });
            roles[i].entry = owner.is_none_or(|n| roles[n].entry)
                && (implicit || s.has_flag("public") || s.has_flag("protected"));
        }
    }
    for (i, service) in module.services.iter().enumerate() {
        if i.is_multiple_of(64) {
            budget.check()?;
        }
        if let Some(id) = r.file_type(descriptor, service)
            && id.file == file
        {
            roles[id.local as usize].entry = true;
        }
    }
    for (i, s) in unit.symbols.iter().enumerate() {
        if !s.params.is_empty() || !s.owner.is_some_and(|n| roles[n as usize].entry) {
            continue;
        }
        let provider = s.kind == Kind::Method && s.name == "provider" && s.has_flag("static");
        if s.kind == Kind::Constructor || provider {
            roles[i].entry = s.has_flag("public")
                || (provider
                    && !s.has_flag("private")
                    && s.owner
                        .is_some_and(|n| unit.symbols[n as usize].kind == Kind::Interface));
        }
    }
    Ok(())
}
