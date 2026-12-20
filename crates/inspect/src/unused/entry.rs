//! Editor usage checks distinguish registered entry points (which keep
//! their containing types reachable) from implicit use by one provider.
use super::{Collector, Resolver, SymbolId, is_deprecated_symbol, possibly_invoked_by_framework};
use crate::profile::Profile;
use anyhow::Result;
use rivo_syntax::{Annotation, Kind, Symbol, is_main};
use std::collections::HashSet;
mod module;
mod results;
mod testing;

#[derive(Clone, Copy, Default)]
pub(super) struct Role {
    /// EntryPointsManager.isEntryPoint. Only this subset exempts all
    /// parameters of a method from the unused parameter inspection.
    pub injected: bool,
    entry: bool,
    implicit: bool,
    can_ignore: bool,
    marked_override: bool,
    jupiter_nested: bool,
}

impl Role {
    pub fn used(self, s: &Symbol) -> bool {
        // In the current file private methods consult implicit providers,
        // but do not perform the global entry-point search.
        self.implicit
            || self.injected
            || self.entry && !(s.kind.callable() && s.has_flag("private"))
    }

    pub fn check_return(self) -> bool {
        !self.entry && !self.can_ignore && !self.marked_override
    }
}

pub(super) struct Entries {
    pub roles: Vec<Role>,
    pub parameters: HashSet<u32>,
}

impl Entries {
    pub fn collect(
        report: &Collector<'_>,
        r: &Resolver<'_>,
        classpath: &rivo_classpath::CheckClasspath,
        file: u32,
        level: Option<u16>,
    ) -> Result<Self> {
        let unit = r.db.unit(file);
        let mut roles = vec![Role::default(); unit.symbols.len()];
        if !report.profile.ignore_module_entries && level.is_none_or(|level| level >= 9) {
            module::mark(r, classpath, file, &mut roles, report.budget)?;
        }
        let mut parameters = HashSet::new();
        for (index, s) in unit.symbols.iter().enumerate() {
            if index.is_multiple_of(128) {
                report.budget.check()?;
            }
            let id = SymbolId {
                file,
                local: index as u32,
            };
            let outer_can_ignore = s
                .owner
                .is_some_and(|owner| roles[owner as usize].can_ignore);
            let nested_owner = s
                .owner
                .is_some_and(|owner| roles[owner as usize].jupiter_nested);
            let role = &mut roles[index];
            role.entry |= is_main(s, unit.lang, level) || is_deprecated_symbol(r, id);
            role.can_ignore = outer_can_ignore || results::can_ignore(r, id);
            role.marked_override = s.kind == Kind::Method
                && s.annotated("Override")
                    .is_some_and(|a| qualified(r, id, a) == "java.lang.Override");
            if report.enhanced {
                role.implicit = possibly_invoked_by_framework(unit, s);
                role.entry |= role.implicit && s.annotated("Override").is_none();
            } else {
                role.entry |= testing::lifecycle(s);
                for annotation in &s.annotations {
                    let name = qualified(r, id, annotation);
                    role.injected |= injected(report.profile, r, &name);
                    if s.kind.is_type() && testing::nested(r, &name) {
                        role.implicit = true;
                        role.jupiter_nested = s.kind == Kind::Class
                            && s.owner.is_some()
                            && !s.has_flag("private")
                            && !s.has_flag("static")
                            && !s.is_anonymous();
                        role.entry |= role.jupiter_nested;
                    }
                    role.implicit |= provider(s, &name);
                    role.entry |=
                        junit_config(s, &name) || testing::test(r, id, &name, nested_owner);
                }
                role.entry |= role.injected;
            }
            for p in &s.params {
                let annotations = unit.parameter_annotations(p);
                if annotations.iter().any(|annotation| {
                    if report.enhanced {
                        return true;
                    }
                    let name = qualified(r, id, annotation);
                    injected(report.profile, r, &name) || spring_mvc(&name)
                }) {
                    parameters.insert(p.at.start);
                }
            }
        }
        // LocalRefUseInfo's strict entry-point cache walks PsiMember
        // children of a class. The syntax index stores owners first.
        for (index, s) in unit.symbols.iter().enumerate().rev() {
            if roles[index].entry
                && !matches!(s.kind, Kind::Local)
                && let Some(owner) = s.owner.map(|o| o as usize)
                && unit.symbols[owner].kind.is_type()
            {
                roles[owner].entry = true;
            }
        }
        Ok(Self { roles, parameters })
    }
}

pub(super) fn qualified(r: &Resolver<'_>, id: SymbolId, annotation: &Annotation) -> String {
    let unit = r.db.unit(id.file);
    let name = rivo_java::annotations::imported(unit, &annotation.name);
    if name.contains('.') {
        name.to_owned()
    } else {
        r.canonical_type(id, name)
    }
}

// EntryPointsManagerBase.getAdditionalAnnotations includes ignore
// annotations contributed by the JUnit and TestNG dead-code extensions.
fn registered(profile: &Profile, name: &str) -> bool {
    profile.entry_annotations.contains(name)
        || matches!(
            name,
            "org.junit.Rule"
                | "org.junit.ClassRule"
                | "org.junit.experimental.theories.DataPoint"
                | "org.junit.experimental.theories.DataPoints"
        )
        || name
            .strip_prefix("org.testng.annotations.")
            .is_some_and(|suffix| {
                matches!(
                    suffix,
                    "Configuration" | "Factory" | "ObjectFactory" | "DataProvider"
                ) || suffix
                    .strip_prefix("Before")
                    .or_else(|| suffix.strip_prefix("After"))
                    .is_some_and(|phase| {
                        matches!(phase, "Class" | "Groups" | "Method" | "Suite" | "Test")
                    })
            })
}

fn injected(profile: &Profile, r: &Resolver<'_>, name: &str) -> bool {
    if registered(profile, name)
        || name.starts_with("javax.ws.rs.")
        || profile
            .entry_prefixes
            .iter()
            .any(|prefix| name.starts_with(prefix))
    {
        return true;
    }
    // Pattern matching is on the direct annotation. MetaAnnotationUtil
    // follows the declarations for concrete qualified names only.
    meta_matches(r, name, |name| registered(profile, name))
}

fn meta_matches(r: &Resolver<'_>, name: &str, matches: impl Fn(&str) -> bool) -> bool {
    if matches(name) {
        return true;
    }
    let [start] = r.db.types_named(name) else {
        return false;
    };
    let mut pending = vec![*start];
    let mut seen = HashSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        if seen.len() > 128 {
            break;
        }
        let declaration = r.db.symbol(id);
        if declaration.kind != Kind::Annotation {
            continue;
        }
        for a in declaration.annotations.iter().take(128) {
            let meta = qualified(r, id, a);
            if matches(&meta) {
                return true;
            }
            if let [next] = r.db.types_named(&meta)
                && pending.len() < 128
            {
                pending.push(*next);
            }
        }
    }
    false
}

fn spring_mvc(name: &str) -> bool {
    matches!(
        name,
        "org.springframework.web.bind.annotation.RequestMapping"
            | "org.springframework.web.bind.annotation.ModelAttribute"
            | "org.springframework.web.bind.annotation.InitBinder"
            | "org.springframework.web.bind.annotation.ExceptionHandler"
    )
}

// The Java EE and microservices providers check methods, not every
// declaration annotated with one of these names. An implicit write to a
// field is different from an implicit use of it.
fn provider(s: &Symbol, name: &str) -> bool {
    if !s.kind.callable() {
        return false;
    }
    spring_mvc(name)
        || name
            .strip_prefix("javax.annotation.")
            .or_else(|| name.strip_prefix("jakarta.annotation."))
            .is_some_and(|suffix| {
                matches!(
                    suffix,
                    "Resource" | "Resources" | "PostConstruct" | "PreDestroy"
                )
            })
        || name
            .strip_prefix("com.fasterxml.jackson.annotation.")
            .is_some_and(|suffix| {
                matches!(
                    suffix,
                    "JsonAnyGetter"
                        | "JsonAnySetter"
                        | "JsonCreator"
                        | "JsonGetter"
                        | "JsonSetter"
                        | "JsonValue"
                        | "JsonProperty"
                )
            })
}

fn junit_config(s: &Symbol, name: &str) -> bool {
    match s.kind {
        Kind::Field | Kind::Constant => matches!(
            name,
            "org.junit.runners.Parameterized.Parameter"
                | "org.junit.jupiter.api.extension.RegisterExtension"
        ),
        Kind::Method if !s.has_flag("abstract") => {
            let is_static = s.has_flag("static");
            match name {
                "org.junit.Before" | "org.junit.After" => !is_static && s.has_flag("public"),
                "org.junit.BeforeClass"
                | "org.junit.AfterClass"
                | "org.junit.runners.Parameterized.Parameters" => is_static && s.has_flag("public"),
                "org.junit.jupiter.api.BeforeEach" | "org.junit.jupiter.api.AfterEach" => {
                    !is_static
                }
                "org.junit.jupiter.api.BeforeAll"
                | "org.junit.jupiter.api.AfterAll"
                | "org.junit.platform.suite.api.BeforeSuite"
                | "org.junit.platform.suite.api.AfterSuite" => is_static,
                _ => false,
            }
        }
        _ => false,
    }
}
