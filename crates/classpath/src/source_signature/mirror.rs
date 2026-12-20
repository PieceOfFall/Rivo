//! SourceFile identifies a compilation unit, which may contain several
//! top-level and nested types. Search and call navigation use the same
//! owner and erasure checks before exposing a source position.
use super::Signatures;
use crate::declarations::View;
use crate::{archive::Location, catalog::Catalog, classfile::Member};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::Source;
use rivo_syntax::{ClassVersion, DeclarationRange, Kind};
use std::{collections::HashMap, sync::Arc};

pub(crate) struct Mirror {
    pub file: Source,
    pub owner: usize,
    pub location: Location,
    version: Option<ClassVersion>,
}

impl Mirror {
    pub fn method(
        &self,
        catalog: &Catalog,
        name: &str,
        kind: Kind,
        descriptor: &str,
    ) -> Option<u32> {
        let unit = &self.file.unit;
        let signatures = Signatures::new(catalog, unit).with_version(self.version);
        unit.symbols
            .iter()
            .position(|s| {
                s.owner == Some(self.owner as u32)
                    && s.kind == kind
                    && s.name == name
                    && signatures.matches(s, descriptor)
            })
            .map(|i| i as u32)
    }

    pub fn lookup(
        project: &Project,
        db: &Catalog,
        primary: Option<&str>,
        version: Option<ClassVersion>,
        fqn: &str,
        budget: &Budget,
    ) -> Result<Option<Self>> {
        Self::lookup_in(project, db, primary, version, fqn, budget, View::Binding)
    }

    pub fn search(
        project: &Project,
        db: &Catalog,
        primary: Option<&str>,
        version: Option<ClassVersion>,
        fqn: &str,
        budget: &Budget,
    ) -> Result<Option<Self>> {
        Self::lookup_in(project, db, primary, version, fqn, budget, View::SdkMirror)
    }

    fn lookup_in(
        project: &Project,
        db: &Catalog,
        primary: Option<&str>,
        version: Option<ClassVersion>,
        fqn: &str,
        budget: &Budget,
        view: View,
    ) -> Result<Option<Self>> {
        let Some(primary) = primary else {
            return Ok(None);
        };
        let Some(loc) = db.get(primary).filter(|l| l.entry.ends_with(".java")) else {
            return Ok(None);
        };
        let Some(file) = db
            .archives
            .declaration_in(project, primary, loc.clone(), view, budget)?
        else {
            return Ok(None);
        };
        let package = primary.rsplit_once('.').map_or("", |(pkg, _)| pkg);
        if file.unit.package != package {
            return Ok(None);
        }
        let Some(owner) = file.unit.symbols.iter().enumerate().position(|(id, s)| {
            s.kind.is_type()
                && !file.unit.is_local_type(id as u32)
                && !s.is_anonymous()
                && file.unit.fqn(id) == fqn
        }) else {
            return Ok(None);
        };
        Ok(Some(Self {
            file,
            owner,
            location: loc.clone(),
            version,
        }))
    }

    pub fn span(&self, catalog: &Catalog, member: Option<&Member<'_>>) -> Option<DeclarationRange> {
        let unit = &self.file.unit;
        let Some(target) = member else {
            return Some(unit.symbols[self.owner].declaration);
        };
        if target.descriptor.starts_with('(') {
            let id = self.method(catalog, target.name, Kind::Method, target.descriptor)?;
            return Some(unit.symbols[id as usize].declaration);
        }
        unit.symbols
            .iter()
            .find(|s| {
                s.owner == Some(self.owner as u32)
                    && s.name == target.name
                    && matches!(s.kind, Kind::Field | Kind::Constant)
            })
            .map(|s| s.declaration)
    }

    /// Retain the compiled declarations and their order. Only automatic
    /// parameter names come from a matched source method. Never mutate
    /// the shared archive cache or import additional source declarations.
    pub fn bind(&self, catalog: &Catalog, binary: &mut Source, budget: &Budget) -> Result<()> {
        let source = &self.file.unit;
        let signatures = Signatures::new(catalog, source).with_version(self.version);
        let mut declarations = HashMap::<&str, Vec<usize>>::new();
        for (i, item) in source.symbols.iter().enumerate() {
            if item.owner == Some(self.owner as u32) && item.kind.callable() {
                declarations.entry(&item.name).or_default().push(i);
            }
        }
        let unit = Arc::make_mut(&mut binary.unit);
        for method in &mut unit.binary_methods {
            let compiled = &mut unit.symbols[method.local as usize];
            let Some(ids) = declarations.get(compiled.name.as_str()) else {
                continue;
            };
            for (n, &index) in ids.iter().enumerate() {
                if n % 64 == 0 {
                    budget.check()?;
                }
                let candidate = &source.symbols[index];
                if candidate.kind != compiled.kind
                    || !signatures.matches(candidate, &method.descriptor)
                {
                    continue;
                }
                method.source = Some(index as u32);
                for &position in &method.inferred {
                    let pos = position as usize;
                    if let Some(param) = candidate.params.get(pos) {
                        compiled.params[pos].name.clone_from(&param.name);
                    }
                }
                break;
            }
        }
        Ok(())
    }
}
