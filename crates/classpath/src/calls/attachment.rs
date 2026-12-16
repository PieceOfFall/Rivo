//! A source archive is authoritative for declared SDK methods. The Java 8
//! compiler also emits implicit constructors and enum members with no
//! matching Java declaration. Only the read-only call scope needs these.
use super::{Budget, Catalog, Location, Project, Result, Source};
use crate::{
    declarations::{MAX_ENTRY, View, binary, relative},
    roots::Kind as RootKind,
};
use rivo_java::CallQuery;
use rivo_syntax::Kind;
use std::sync::Arc;

impl Catalog {
    pub(super) fn call_declaration(
        &self,
        project: &Project,
        name: &str,
        loc: Location,
        query: Option<&CallQuery<'_>>,
        budget: &Budget,
    ) -> Result<Option<Source>> {
        let view = if query.is_some() {
            View::CallTarget
        } else {
            View::Binding
        };
        let source = self
            .archives
            .declaration_in(project, name, loc.clone(), view, budget)?;
        if !matches!(self.archives.roots[loc.root].kind, RootKind::SdkSources)
            || !loc.entry.ends_with(".java")
        {
            return Ok(source);
        }
        let Some(file) = &source else {
            return Ok(None);
        };
        let simple = name.rsplit('.').next().unwrap_or(name);
        let constructor = match query {
            Some(q) => q.name() == name || (q.owner() == Some(name) && q.member() == simple),
            // Every constructor chain can end in Object's implicit super().
            None => name == "java.lang.Object",
        };
        let enum_api = query
            .is_some_and(|q| q.owner() == Some(name) && matches!(q.member(), "values" | "valueOf"));
        if !(constructor || enum_api) {
            return Ok(source);
        }
        let Some(stem) = loc.entry.strip_suffix(".java") else {
            return Ok(source);
        };
        let top = stem.replace('/', ".");
        let class = if name == top {
            stem.to_owned()
        } else if let Some(inner) = name.strip_prefix(&top).and_then(|p| p.strip_prefix('.')) {
            format!("{stem}${}", inner.replace('.', "$"))
        } else {
            return Ok(source);
        };
        let Some((ty, decl)) = file
            .unit
            .symbols
            .iter()
            .enumerate()
            .find(|(id, s)| s.name == simple && s.kind.is_type() && file.unit.fqn(*id) == name)
        else {
            return Ok(source);
        };
        let generated = enum_api && decl.kind == Kind::Enum
            || constructor
                && matches!(decl.kind, Kind::Class | Kind::Enum)
                && !file
                    .unit
                    .symbols
                    .iter()
                    .any(|s| s.owner == Some(ty as u32) && s.kind == Kind::Constructor);
        if !generated {
            return Ok(source);
        }
        let Some((root, rt)) = self
            .archives
            .roots
            .iter()
            .enumerate()
            .find(|(_, r)| r.kind == RootKind::SdkJar && r.path.ends_with("jre/lib/rt.jar"))
        else {
            return Ok(source);
        };
        let binary = Location {
            root,
            entry: format!("{class}.class"),
        };
        let Some(bytes) = self.archives.optional(&binary, budget)? else {
            return Ok(source);
        };
        if bytes.len() as u64 > MAX_ENTRY {
            return Ok(None);
        }
        let unit = binary::call_unit(name, &bytes, budget)?;
        let path = format!("{}!/{}", relative(project.root(), &rt.path), binary.entry);
        if constructor && let Some(q) = query {
            // A class-name search can also return declared methods from
            // the same file. Retain their parameters and documentation.
            let Some(mut generated) = unit
                .symbols
                .into_iter()
                .find(|s| s.owner == Some(0) && s.kind == Kind::Constructor && s.params.is_empty())
            else {
                return Ok(source);
            };
            let mut mixed = file.clone();
            generated.owner = Some(ty as u32);
            Arc::make_mut(&mut mixed.unit).symbols.push(generated);
            mixed.bytes += bytes.len() as u64;
            if q.owner() == Some(name) || (decl.owner.is_some() && q.name() == name) {
                mixed.path = path;
            }
            return Ok(Some(mixed));
        }
        Ok(Some(Source {
            path,
            unit: Arc::new(unit),
            bytes: bytes.len() as u64,
        }))
    }
}
