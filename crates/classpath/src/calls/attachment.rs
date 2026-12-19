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

fn binary_stem(name: &str, path: &str) -> Option<String> {
    let stem = path.strip_suffix(".java")?;
    let top = stem.replace('/', ".");
    if name == top {
        return Some(stem.to_owned());
    }
    let inner = name.strip_prefix(&top)?.strip_prefix('.')?;
    Some(format!("{stem}${}", inner.replace('.', "$")))
}

impl Catalog {
    // A compiled class need not be the primary type in its source file.
    // Only look up a simple SourceFile name in the same SDK package. The
    // hint alone cannot establish ownership, even for a matching filename.
    pub(super) fn attached_location(
        &self,
        name: &str,
        loc: Location,
        budget: &Budget,
    ) -> Result<Location> {
        if !loc.binary()
            || !self.sdk_sources
            || self.archives.roots[loc.root].kind != RootKind::SdkJar
        {
            return Ok(loc);
        }
        let Some(decl) =
            self.archives
                .signature_in(name, &loc, MAX_ENTRY, View::CallTarget, budget)?
        else {
            return Ok(loc);
        };
        let Some(primary) = decl.unit.binary_source.as_deref() else {
            return Ok(loc);
        };
        let package = primary.rsplit_once('.').map_or("", |(pkg, _)| pkg);
        let Some(src) = self
            .get(primary)
            .filter(|s| self.archives.roots[s.root].kind == RootKind::SdkSources)
        else {
            return Ok(loc);
        };
        if let Some(file) = self.archives.signature(primary, src, MAX_ENTRY, budget)?
            && file.unit.package == package
            && file
                .unit
                .symbols
                .iter()
                .enumerate()
                .any(|(id, s)| s.kind.is_type() && file.unit.fqn(id) == name)
        {
            return Ok(src.clone());
        }
        Ok(loc)
    }

    // The archive index contains one record per binary class. For a
    // modular JDK the catalog also has src.zip entries, where one source
    // can repeat a type already indexed from a different class file.
    pub(crate) fn indexed_binary(&self, name: &str, source: &Location) -> Option<Location> {
        if !self.archives.roots[source.root].sdk() {
            return self
                .library_binaries
                .get(name)
                .or_else(|| self.get(name).filter(|loc| loc.binary()))
                .cloned();
        }
        if self.archives.roots[source.root].kind == RootKind::SdkSources
            && let Some((module, path)) = source.entry.split_once('/')
            && module.contains('.')
        {
            let class = binary_stem(name, path)?;
            return self
                .archives
                .roots
                .iter()
                .enumerate()
                .find_map(|(root, r)| {
                    let prefix = match &r.kind {
                        RootKind::Jmod(m) if m == module => "classes",
                        RootKind::Image => module,
                        _ => return None,
                    };
                    Some(Location {
                        root,
                        entry: format!("{prefix}/{class}.class"),
                    })
                });
        }
        self.sdk_binary(name, source)
    }

    // Secondary and nested owners keep their own JVM name even when
    // their source location is the compilation unit of a different class.
    pub(super) fn sdk_binary(&self, name: &str, source: &Location) -> Option<Location> {
        if let Some(loc) = self.get(name)
            && loc.binary()
            && self.archives.roots[loc.root].kind == RootKind::SdkJar
        {
            return Some(loc.clone());
        }
        if self.archives.roots[source.root].kind != RootKind::SdkSources {
            return None;
        }
        let class = binary_stem(name, &source.entry)?;
        let root = self.sdk_origins.get(name).copied().or_else(|| {
            self.archives
                .roots
                .iter()
                .position(|r| r.kind == RootKind::SdkJar && r.path.ends_with("jre/lib/rt.jar"))
        })?;
        Some(Location {
            root,
            entry: format!("{class}.class"),
        })
    }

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
            View::CallBinding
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
        let Some(binary) = self.sdk_binary(name, &loc) else {
            return Ok(source);
        };
        let rt = &self.archives.roots[binary.root];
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
