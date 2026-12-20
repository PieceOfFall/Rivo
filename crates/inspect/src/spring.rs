//! Spring's Java providers operate on resolved annotations. Project markers,
//! module support and the per-inspection minimum version are separate gates.
use crate::{
    Collector, Severity,
    annotations::{meta_matches, qualified, resolved},
};
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_core::Budget;
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::Kind;
use std::path::Path;

pub(crate) const COMPONENT: &str = "org.springframework.stereotype.Component";
const AUTOWIRED: &str = "org.springframework.beans.factory.annotation.Autowired";
const BEAN: &str = "org.springframework.context.annotation.Bean";
const WRITES: &[&str] = &[
    AUTOWIRED,
    "org.springframework.beans.factory.annotation.Required",
    BEAN,
    "org.springframework.beans.factory.annotation.Value",
    "org.springframework.jmx.export.annotation.ManagedOperation",
    "org.springframework.jmx.export.annotation.ManagedAttribute",
    "org.springframework.scheduling.annotation.Scheduled",
    "org.springframework.scheduling.annotation.Schedules",
    "org.springframework.test.context.transaction.BeforeTransaction",
    "org.springframework.test.context.transaction.AfterTransaction",
];

pub(crate) fn version(cp: &CheckClasspath, budget: &Budget) -> Result<Option<(u32, u32)>> {
    let Some(raw) = cp.spring_version(budget)? else {
        return Ok(None);
    };
    let mut parts = raw.split(['.', '-']);
    let Some(major) = parts.next().and_then(|v| v.parse().ok()) else {
        return Ok(None);
    };
    let minor = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    Ok((major >= 1).then_some((major, minor)))
}

pub(crate) fn write_annotations_present(r: &Resolver<'_>) -> bool {
    WRITES.iter().any(|name| resolved(r, name))
}

pub(crate) fn write_annotation(r: &Resolver<'_>, name: &str) -> bool {
    WRITES.contains(&name)
        || meta_matches(r, name, |n| {
            matches!(
                n,
                AUTOWIRED
                    | BEAN
                    | "org.springframework.beans.factory.annotation.Value"
                    | "org.springframework.scheduling.annotation.Scheduled"
            ) && resolved(r, n)
        })
}

fn annotated(r: &Resolver<'_>, id: SymbolId, name: &str) -> bool {
    r.db.symbol(id).annotations.iter().any(|a| {
        let declared = qualified(r, id, a);
        meta_matches(r, &declared, |n| n == name && resolved(r, n))
    })
}

fn component(r: &Resolver<'_>, id: SymbolId) -> bool {
    annotated(r, id, COMPONENT)
}

fn is_candidate(r: &Resolver<'_>, id: SymbolId) -> bool {
    let s = r.db.symbol(id);
    s.kind.is_type()
        && s.kind != Kind::Annotation
        && !s.is_anonymous()
        && !r.db.unit(id.file).is_local_type(id.local)
}

// Recover explicit Java configuration factories and abstract base classes
// via actual type references. Avoid a whole-project scan per injection site.
fn mapped_in_java(r: &Resolver<'_>, id: SymbolId, budget: &Budget) -> Result<bool> {
    let class = r.db.symbol(id);
    let target = r.db.fqn(id);
    for (i, site) in r.db.references_named(&class.name).iter().enumerate() {
        if i.is_multiple_of(64) {
            budget.check()?;
        }
        let Some(local) = r.db.reference(*site).owner() else {
            continue;
        };
        let candidate = SymbolId {
            file: site.file,
            local,
        };
        let s = r.db.symbol(candidate);
        if s.kind == Kind::Method
            && annotated(r, candidate, BEAN)
            && r.type_name(candidate, &s.ty) == target
        {
            return Ok(true);
        }
        if class.has_flag("abstract")
            && s.kind.is_type()
            && component(r, candidate)
            && r.assignable_types(&r.db.fqn(candidate)).contains(&target)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_managed(r: &Resolver<'_>, id: SymbolId, budget: &Budget) -> Result<bool> {
    let class = r.db.symbol(id);
    if class.has_flag("abstract")
        && annotated(
            r,
            id,
            "org.springframework.context.annotation.Configuration",
        )
    {
        return Ok(true);
    }
    for parent in r.assignable_types(&r.db.fqn(id)) {
        if matches!(
            parent.as_str(),
            "org.springframework.web.context.support.SpringBeanAutowiringSupport"
                | "org.springframework.beans.factory.FactoryBean"
                | "org.springframework.data.repository.Repository"
                | "javax.validation.ConstraintValidator"
                | "jakarta.validation.ConstraintValidator"
        ) {
            return Ok(true);
        }
        if let [owner] = r.db.types_named(&parent) {
            for a in &r.db.symbol(*owner).annotations {
                let name = qualified(r, *owner, a);
                if meta_matches(r, &name, |n| {
                    matches!(
                        n,
                        "javax.servlet.annotation.WebServlet"
                            | "jakarta.servlet.annotation.WebServlet"
                            | "javax.ws.rs.Path"
                            | "jakarta.ws.rs.Path"
                            | "org.springframework.test.context.ContextHierarchy"
                            | "org.springframework.test.context.ContextConfiguration"
                            | "org.springframework.test.context.BootstrapWith"
                            | "org.springframework.beans.factory.annotation.Configurable"
                    ) && resolved(r, n)
                }) {
                    return Ok(true);
                }
            }
        }
    }
    mapped_in_java(r, id, budget)
}

fn autowire(r: &Resolver<'_>, name: &str) -> bool {
    matches!(
        name,
        "javax.inject.Inject"
            | "jakarta.inject.Inject"
            | "javax.annotation.Resource"
            | "jakarta.annotation.Resource"
    ) || meta_matches(r, name, |n| n == AUTOWIRED && resolved(r, n))
}

pub(crate) fn inspect(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    cp: &CheckClasspath,
    file: u32,
    text: &str,
) -> Result<()> {
    let Some(version) = version(cp, report.budget)? else {
        return Ok(());
    };
    let path = Path::new(r.db.path(file));
    let recommendations = version >= (4, 3)
        && cp
            .model()
            .module_for(path)
            .is_some_and(|m| !m.is_test_path(path));
    let mut owners = std::collections::HashMap::new();
    for (local, s) in r.db.unit(file).symbols.iter().enumerate() {
        if local.is_multiple_of(128) {
            report.budget.check()?;
        }
        if s.annotations.is_empty()
            || !matches!(s.kind, Kind::Field | Kind::Constant | Kind::Method)
        {
            continue;
        }
        let id = SymbolId {
            file,
            local: local as u32,
        };
        let Some(owner) = r.db.owner_type(id) else {
            continue;
        };
        for a in &s.annotations {
            let name = qualified(r, id, a);
            if !resolved(r, &name) || !autowire(r, &name) {
                continue;
            }
            if s.has_flag("static") {
                report.add(
                    report.lines.position(s.at.start as usize)?,
                    Severity::Warning,
                    Some("SpringStaticMembersAutowiring"),
                    "Don't autowire static members".into(),
                );
            }
            if !is_candidate(r, owner) {
                continue;
            }
            let (stereotype, managed) = owners
                .entry(owner)
                .or_insert_with(|| (component(r, owner), None));
            if *stereotype {
                if recommendations
                    && s.kind != Kind::Method
                    && !matches!(
                        name.as_str(),
                        "javax.annotation.Resource" | "jakarta.annotation.Resource"
                    )
                {
                    report.add(
                        report.lines.position(a.at.start as usize)?,
                        Severity::WeakWarning,
                        Some("SpringAutowiredFieldsWarningInspection"),
                        "Field injection is not recommended".into(),
                    );
                }
            } else if name == AUTOWIRED {
                let valid = if let Some(valid) = *managed {
                    valid
                } else {
                    let valid = is_managed(r, owner, report.budget)?;
                    *managed = Some(valid);
                    valid
                };
                if !valid {
                    let start = a.at.start as usize;
                    let source = &text[start..a.at.end as usize];
                    let Some(offset) = source.split('(').next().and_then(|n| n.rfind("Autowired"))
                    else {
                        continue;
                    };
                    report.add(report.lines.position(start+offset)?,Severity::Error,
                        Some("SpringJavaInjectionPointsAutowiringInspection"),
                        "Autowired members must be defined in valid Spring bean (@Component|@Service|...)".into());
                }
            }
        }
    }
    Ok(())
}
