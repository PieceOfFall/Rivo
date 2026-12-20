//! ImplicitUsageProvider decisions. A lifecycle callback does not mark
//! its owner as a general Java entry point or consume all its parameters.
use super::{Collector, Resolver, Role, SymbolId, meta_matches};
use crate::{
    annotations::resolved as annotation,
    spring::{self, COMPONENT},
};
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_syntax::{Kind, Symbol};

const CONNECTION: &str =
    "org.springframework.boot.testcontainers.service.connection.ServiceConnection";
const MAPPING: &str = "org.springframework.web.bind.annotation.RequestMapping";
const EVENT: &str = "org.springframework.context.event.EventListener";

#[derive(Default)]
pub(super) struct Support {
    module: bool,
    project: bool,
    mappings: bool,
}

pub(super) fn mvc(r: &Resolver<'_>, name: &str) -> bool {
    matches!(
        name,
        MAPPING
            | "org.springframework.web.bind.annotation.ModelAttribute"
            | "org.springframework.web.bind.annotation.InitBinder"
            | "org.springframework.web.bind.annotation.ExceptionHandler"
    ) && annotation(r, name)
}

impl Support {
    pub fn for_file(
        report: &Collector<'_>,
        classpath: &CheckClasspath,
        r: &Resolver<'_>,
    ) -> Result<Self> {
        if report.enhanced {
            return Ok(Self::default());
        }
        let module = spring::version(classpath, report.budget)?.is_some();
        let project = module
            || (spring::write_annotations_present(r) || annotation(r, CONNECTION))
                && classpath.has_project_library(
                    report.project,
                    &["spring-core"],
                    report.budget,
                )?;
        let mappings = module
            && classpath.has_project_library(
                report.project,
                &["spring-web", "spring-webmvc", "spring-webflux"],
                report.budget,
            )?;
        Ok(Self {
            module,
            project,
            mappings,
        })
    }

    pub fn observe(&self, r: &Resolver<'_>, s: &Symbol, name: &str, role: &mut Role) {
        if matches!(s.kind, Kind::Local | Kind::Interface | Kind::Annotation)
            || !annotation(r, name)
        {
            return;
        }
        // SpringBootTestingImplicitUsageProvider recognizes a service
        // connection even without a versioned module. For a private field
        // the local inspection still distinguishes usage from reads.
        if self.project && meta_matches(r, name, |n| n == CONNECTION && annotation(r, n)) {
            if matches!(s.kind, Kind::Field | Kind::Constant) && s.has_flag("private") {
                role.spring.written = true;
            } else {
                role.implicit = true;
            }
        }
        if !s.kind.is_type() && self.project && spring::write_annotation(r, name) {
            if s.kind.callable() {
                role.implicit = true;
            } else {
                // An implicit write suppresses "never assigned". It does
                // not imply that anyone has ever read a field.
                role.spring.written = true;
            }
        }
        if matches!(s.kind, Kind::Field | Kind::Constant) {
            return;
        }
        if s.kind.is_type() {
            role.implicit |= name == "org.aspectj.lang.annotation.Aspect";
            role.spring.regular |=
                matches!(name, COMPONENT | "org.springframework.stereotype.Service");
            role.spring.stereotype |=
                self.module && meta_matches(r, name, |n| n == COMPONENT && annotation(r, n));
            return;
        }

        let pointcut = name == "org.aspectj.lang.annotation.Pointcut";
        role.spring.pointcut |= pointcut;
        role.implicit |= pointcut
            || matches!(
                name,
                "org.aspectj.lang.annotation.Before"
                    | "org.aspectj.lang.annotation.After"
                    | "org.aspectj.lang.annotation.Around"
                    | "org.aspectj.lang.annotation.AfterReturning"
                    | "org.aspectj.lang.annotation.AfterThrowing"
            )
            || mvc(r, name)
            || s.has_flag("static")
                && name == "org.springframework.test.context.DynamicPropertySource";

        if !s.has_flag("abstract")
            && (matches!(
                name,
                "org.springframework.context.annotation.Bean"
                    | "org.springframework.jmx.export.annotation.ManagedOperation"
                    | "org.springframework.jmx.export.annotation.ManagedAttribute"
                    | "org.springframework.scheduling.annotation.Scheduled"
                    | "org.springframework.scheduling.annotation.Schedules"
                    | "javax.annotation.PostConstruct"
                    | "jakarta.annotation.PostConstruct"
                    | "javax.annotation.PreDestroy"
                    | "jakarta.annotation.PreDestroy"
            ) || meta_matches(r, name, |n| n == EVENT && annotation(r, n)))
        {
            role.spring.lifecycle = true;
            role.implicit = true;
        }
        if self.mappings && !role.implicit && s.kind == Kind::Method && !s.has_flag("static") {
            role.implicit = meta_matches(r, name, |n| n == MAPPING && annotation(r, n));
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Hooks {
    regular: bool,
    stereotype: bool,
    lifecycle: bool,
    pub pointcut: bool,
    pub written: bool,
}

pub(super) fn finish(r: &Resolver<'_>, file: u32, roles: &mut [Role]) {
    let unit = r.db.unit(file);
    // Members appear after their owner. A later factory can also make an
    // earlier constructor used, so aggregate before visiting constructors.
    for (index, s) in unit.symbols.iter().enumerate().rev() {
        let hooks = roles[index].spring;
        if hooks.lifecycle
            && s.kind == Kind::Method
            && let Some(owner) = s.owner
        {
            roles[owner as usize].spring.lifecycle = true;
        }
        if !hooks.regular && !hooks.stereotype {
            continue;
        }
        let id = SymbolId {
            file,
            local: index as u32,
        };
        if s.is_anonymous() || unit.is_local_type(id.local) {
            continue;
        }
        let mapped = if hooks.regular {
            hooks.lifecycle
                || r.direct_super_types(id).iter().any(|(name, parent)| {
                    !matches!(name.as_str(), "java.lang.Object" | "java.lang.Record")
                        && (parent.is_some() || r.platform_parent(name, file))
                })
        } else {
            hooks.stereotype
        };
        roles[index].implicit |= mapped;
        roles[index].spring.stereotype |= mapped;
    }
    for (index, s) in unit.symbols.iter().enumerate() {
        if s.kind == Kind::Constructor
            && let Some(owner) = s.owner
        {
            roles[index].implicit |= roles[owner as usize].spring.stereotype;
        }
    }
}
