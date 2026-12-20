//! Javadoc resolution and accessibility use different scopes. Start at
//! the project snapshot, never the compilation overlay that has already
//! discarded private declarations. No expanded ABI escapes this pass.
use super::CheckClasspath;
mod inputs;
use crate::catalog::Catalog;
use anyhow::Result;
use inputs::Inputs;
use rivo_core::{Budget, Project};
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::{
    Expr, Kind, Unit,
    javadoc::{DocReference, Link, SourceLink},
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocAccess {
    #[default]
    Accessible,
    Missing,
    Inaccessible,
    /// No usable declaration, e.g. when a class exceeded the ABI budget.
    Unknown,
}

#[derive(Clone, Copy, Debug)]
pub enum ValueError {
    Field,
    Static,
    Initializer,
}

#[derive(Default)]
pub struct DocResolution {
    pub class: DocAccess,
    pub member: DocAccess,
    pub value_error: Option<ValueError>,
    pub parameters: Vec<(usize, usize, DocAccess)>,
}

#[derive(Default)]
pub struct DocLinks {
    sites: HashMap<u32, DocResolution>,
}

impl DocLinks {
    pub fn get(&self, start: u32) -> Option<&DocResolution> {
        self.sites.get(&start)
    }
}

fn value_error(
    r: &Resolver<'_>,
    id: SymbolId,
    library: &crate::documentation::Library<'_>,
    project: &Project,
    budget: &Budget,
) -> Result<Option<ValueError>> {
    let s = r.db.symbol(id);
    if !matches!(s.kind, Kind::Field | Kind::Constant) {
        return Ok(Some(ValueError::Field));
    }
    let implicit = r.db.owner_type(id).is_some_and(|owner| {
        matches!(r.db.symbol(owner).kind, Kind::Interface | Kind::Annotation)
            || (r.db.symbol(owner).kind == Kind::Enum && s.kind == Kind::Constant)
    });
    if !s.has_flag("static") && !implicit {
        return Ok(Some(ValueError::Static));
    }
    let constant = if r.db.unit(id.file).binary_version.is_some() {
        !matches!(s.value, Expr::Unknown)
    } else {
        r.doc_constant_initializer(id, project, library, budget)?
    };
    Ok((!constant).then_some(ValueError::Initializer))
}

fn platform(name: &str) -> Option<String> {
    if name.contains('.') {
        rivo_java_se::is_platform_type(name).then(|| name.to_owned())
    } else {
        let full = format!("java.lang.{name}");
        rivo_java_se::is_platform_type(&full).then_some(full)
    }
}

fn qualified(r: &Resolver<'_>, file: u32, context: Option<u32>, name: &str) -> String {
    let resolved = context.map_or_else(
        || name.to_owned(),
        |local| r.type_name(SymbolId { file, local }, name),
    );
    platform(&resolved).unwrap_or(resolved)
}

fn references<'a>(
    unit: &'a Unit,
    text: &'a str,
) -> impl Iterator<Item = (&'a DocReference, SourceLink<'a>)> {
    unit.doc_references.iter().filter_map(|site| {
        let target = site.in_source(text)?;
        matches!(
            target.tag,
            "link" | "linkplain" | "see" | "uses" | "provides" | "exception" | "throws" | "value"
        )
        .then_some((site, target))
    })
}

fn type_name(raw: &str) -> &str {
    let name = raw.rsplit_once('/').map_or(raw, |(_, name)| name);
    name.split(['<', '[']).next().unwrap_or(name)
}

impl CheckClasspath {
    pub fn doc_links(
        &self,
        project: &Project,
        file: u32,
        text: &str,
        budget: &Budget,
    ) -> Result<DocLinks> {
        let Some(source) = &self.doc_source else {
            return Ok(DocLinks::default());
        };
        let unit = source.unit(file);
        let (mut inputs, catalog) = Inputs::gather(self, project, source, file, text, budget)?;
        let overlay;
        let db = if inputs.sources.is_empty() {
            source.as_ref()
        } else {
            let release = catalog.as_ref().and_then(|c| c.sdk_release);
            overlay = source.with_declarations_at(
                std::mem::take(&mut inputs.sources),
                release,
                budget,
            )?;
            &overlay
        };
        let r = Resolver::new(db);
        let scope = self
            .source_set(source, file)
            .map(|(module, tests)| self.compile_scope(module, tests, budget))
            .transpose()?;
        let in_scope = |id: SymbolId| {
            if (id.file as usize) < source.files.len() {
                scope.as_ref().is_none_or(|scope| {
                    self.source_set(source, id.file)
                        .is_none_or(|(module, tests)| scope.includes(module, tests))
                })
            } else {
                !inputs.hidden.contains(db.path(id.file))
            }
        };
        let lookup = Lookup {
            r,
            file,
            budget,
            catalog: catalog.as_deref(),
            inputs: &inputs,
            in_scope: &in_scope,
        };
        let mut result = DocLinks::default();
        let mut constants = HashMap::new();
        let library =
            crate::documentation::Library::new(catalog.as_deref(), &self.libraries.sdk, budget);
        for (site, target) in references(unit, text) {
            budget.check()?;
            let (mut status, field) = lookup.site(site.context, &target)?;
            if let Some(id) = field {
                status.value_error = if let Some(&issue) = constants.get(&id) {
                    issue
                } else {
                    let issue = value_error(&lookup.r, id, &library, project, budget)?;
                    constants.insert(id, issue);
                    issue
                };
            }
            result.sites.insert(site.start, status);
        }
        Ok(result)
    }
}

struct Lookup<'a> {
    r: Resolver<'a>,
    file: u32,
    budget: &'a Budget,
    catalog: Option<&'a Catalog>,
    inputs: &'a Inputs,
    in_scope: &'a dyn Fn(SymbolId) -> bool,
}

impl Lookup<'_> {
    fn access(&self, context: Option<u32>, id: SymbolId) -> DocAccess {
        if (self.in_scope)(id) && self.r.doc_accessible(self.file, context, id) {
            DocAccess::Accessible
        } else {
            DocAccess::Inaccessible
        }
    }

    fn resolve(
        &self,
        context: Option<u32>,
        name: &str,
        package: bool,
    ) -> Result<(Option<SymbolId>, DocAccess)> {
        let r = &self.r;
        let file = self.file;
        if let Some(class) = r.doc_class(file, context, name) {
            return Ok((Some(class), self.access(context, class)));
        }
        let key = qualified(r, file, context, name);
        let valid = rivo_syntax::java_keyword(name)
            || r.doc_type_parameter(file, context, name)
            || rivo_java_se::is_platform_type(&key)
            || package
                && (r.db.unit(file).package == name
                    || self.catalog.is_some_and(|c| c.classes.has_package(name))
                    || r.has_source_package(name, self.budget)?);
        let state = if valid {
            DocAccess::Accessible
        } else if self.inputs.limited || self.inputs.unavailable.contains(&key) || name.is_empty() {
            DocAccess::Unknown
        } else {
            DocAccess::Missing
        };
        Ok((None, state))
    }

    /// PsiDocReferenceHolderImpl tries an unqualified member only when its
    /// child class/package failed. Only a unique result hides that error.
    fn bare_member(&self, context: Option<u32>, link: Link<'_>) -> Result<bool> {
        let Some(receiver) = self.r.doc_class(self.file, context, "") else {
            return Ok(false);
        };
        Ok(self
            .r
            .doc_candidates(
                self.file,
                context,
                receiver,
                link.bare_member(),
                self.budget,
            )?
            .len()
            == 1)
    }

    fn site(
        &self,
        context: Option<u32>,
        target: &SourceLink<'_>,
    ) -> Result<(DocResolution, Option<SymbolId>)> {
        let link = target.link;
        let qualifier = type_name(link.qualifier);
        let (class, state) = self.resolve(context, qualifier, true)?;
        let mut status = DocResolution {
            class: state,
            ..DocResolution::default()
        };
        for (at, name) in target.component_types() {
            let (_, state) = self.resolve(context, type_name(name), false)?;
            if target.bare_holders
                && state == DocAccess::Missing
                && let Some(holder) = Link::parse(name)
                && self.bare_member(context, holder)?
            {
                continue;
            }
            if matches!(state, DocAccess::Inaccessible | DocAccess::Missing) {
                status.parameters.push((at, name.len(), state));
            }
        }
        if link.member.is_none() {
            if state == DocAccess::Missing
                && !qualifier.contains('.')
                && self.bare_member(context, link)?
            {
                status.class = DocAccess::Accessible;
            }
            return Ok((status, None));
        }
        let Some(class) = class else {
            status.member = if state == DocAccess::Missing {
                state
            } else {
                DocAccess::Unknown
            };
            return Ok((status, None));
        };
        let candidates = self
            .r
            .doc_candidates(self.file, context, class, link, self.budget)?;
        let field = match candidates.as_slice() {
            [id] if target.tag == "value" => Some(*id),
            _ => None,
        };
        status.member = if candidates.is_empty() {
            if self.r.implicit_doc_member(self.file, context, class, link) {
                if (self.in_scope)(class) {
                    DocAccess::Accessible
                } else {
                    DocAccess::Inaccessible
                }
            } else if self.inputs.limited || !self.r.hierarchy_resolved(class) {
                DocAccess::Unknown
            } else {
                DocAccess::Missing
            }
        } else if candidates
            .into_iter()
            .any(|id| self.access(context, id) == DocAccess::Inaccessible)
        {
            DocAccess::Inaccessible
        } else {
            DocAccess::Accessible
        };
        Ok((status, field))
    }
}
