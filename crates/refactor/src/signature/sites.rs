//! Collect declarations and bound calls. Never substitute a same-name text match.
use super::{Analysis, parameters::Slot};
use crate::Stop;
use anyhow::Result;
use rivo_core::{Project, slash};
use rivo_framework::mybatis::Mapper;
use rivo_java::{Definition, SymbolId};
use rivo_syntax::{Kind, Lang, Span, UseKind};
use std::collections::BTreeMap;

pub(super) struct Site {
    pub at: Span,
    pub method: SymbolId,
    pub declaration: bool,
}

impl Analysis<'_> {
    pub fn collect(&mut self, project: &Project, name: &str) -> Result<BTreeMap<u32, Vec<Site>>> {
        let db = self.resolver.db;
        let mut files = BTreeMap::<u32, Vec<Site>>::new();
        let mut interfaces = Vec::new();
        self.check_kotlin(project, name)?;
        for &method in &self.family {
            self.budget.check()?;
            self.check_declaration(method)?;
            let symbol = db.symbol(method);
            files.entry(method.file).or_default().push(Site {
                method,
                at: symbol.at,
                declaration: true,
            });
            if let Some(owner) = db.owner_type(method)
                && db.symbol(owner).kind == Kind::Interface
            {
                interfaces.push(db.fqn(owner));
            }
            let usages = self.resolver.usages(method.into(), self.budget)?;
            if let Some(&ambiguous) = usages.ambiguous.first() {
                let r = db.reference(ambiguous);
                return Err(Stop::new(
                    "ambiguous_call",
                    "Disambiguate the overloaded call before changing this signature.",
                )
                .at(db.path(ambiguous.file), r.at)
                .into());
            }
            for reference in usages.references {
                self.budget.check()?;
                let r = db.reference(reference);
                let path = db.path(reference.file);
                if r.kind == UseKind::MethodRef {
                    return Err(Stop::new("method_reference","Expand the method reference to an explicit call before changing its arity or order.")
                        .at(path,r.at).into());
                }
                if r.kind != UseKind::Call {
                    return Err(Stop::new(
                        "unsupported_caller",
                        "Only ordinary positional calls are supported.",
                    )
                    .at(path, r.at)
                    .into());
                }
                files.entry(reference.file).or_default().push(Site {
                    method,
                    at: r.at,
                    declaration: false,
                });
            }
        }
        for &id in db.references_named(name) {
            self.budget.check()?;
            let r = db.reference(id);
            if (r.kind == UseKind::MethodRef
                || r.kind == UseKind::Call && r.args.len() == self.layout.positions.len())
                && self.resolver.definition(id).is_none()
            {
                let kind = if r.kind == UseKind::MethodRef {
                    "method_reference"
                } else {
                    "unresolved_call"
                };
                return Err(Stop::new(kind,"An unresolved reference could depend on this signature. Qualify its receiver or resolve the call first.")
                    .at(db.path(id.file),r.at).into());
            }
        }
        if !interfaces.is_empty() {
            self.check_implicit(&interfaces)?;
            for path in project.files(false, self.budget)? {
                if path.extension().is_none_or(|e| e != "xml") {
                    continue;
                }
                self.budget.check()?;
                let text = project.text(&path)?;
                if text.contains("<mapper")
                    && text.contains(name)
                    && let Some(mapper) = Mapper::parse(&text, self.budget)?
                    && interfaces
                        .iter()
                        .any(|owner| mapper.method_links(owner, name).next().is_some())
                {
                    return Err(Stop::new("mapper_contract",format!("Check the MyBatis parameter contract in {} before changing this method.",slash(&path))).into());
                }
            }
        }
        Ok(files)
    }

    fn check_declaration(&self, method: SymbolId) -> Result<()> {
        let db = self.resolver.db;
        let unit = db.unit(method.file);
        let s = db.symbol(method);
        let path = db.path(method.file);
        let stop = |kind: &str, hint: &str| Stop::new(kind, hint).at(path, s.at);
        if unit.lang != Lang::Java
            || s.has_flag("native")
            || s.params.len() != self.layout.positions.len()
        {
            return Err(stop(
                "unsupported_declaration",
                "Select a Java method with ordinary source declarations.",
            )
            .into());
        }
        if s.annotated("Override").is_some()
            && !self
                .family
                .iter()
                .any(|&base| self.resolver.overrides(method, base))
        {
            return Err(stop(
                "external_override",
                "The overridden declaration is outside the resolved source hierarchy.",
            )
            .into());
        }
        if let Some(id) = db.owner_type(method)
            && ["Mapper", "FunctionalInterface", "FeignClient"]
                .iter()
                .any(|a| db.symbol(id).annotated(a).is_some())
        {
            return Err(stop("external_contract","The method belongs to a framework or functional interface. Review its external consumers first.").into());
        }
        for (index, param) in s.params.iter().enumerate() {
            if self.layout.positions[index].is_some() {
                continue;
            }
            let parameter = Definition {
                symbol: method,
                parameter: Some(index as u32),
            };
            if unit.refs.iter().any(|r| {
                s.extent.contains(&r.at.start)
                    && r.name == db.definition_name(parameter)
                    && r.kind == UseKind::Value
            }) {
                return Err(Stop::new(
                    "used_parameter",
                    format!("Remove uses of parameter '{}' first.", param.name),
                )
                .at(path, param.at)
                .into());
            }
        }
        for slot in &self.layout.slots {
            let Slot::Add { name, .. } = slot else {
                continue;
            };
            if s.params.iter().any(|p| p.name == *name)
                || unit.symbols.iter().any(|local| {
                    local.kind == Kind::Local
                        && s.extent.contains(&local.at.start)
                        && local.name == *name
                })
                || unit.refs.iter().any(|r| {
                    s.extent.contains(&r.at.start) && &r.name == name && r.kind == UseKind::Value
                })
            {
                return Err(Stop::new(
                    "name_capture",
                    format!("Choose a new parameter name. '{name}' is already used here."),
                )
                .at(path, s.at)
                .into());
            }
        }
        Ok(())
    }
}
