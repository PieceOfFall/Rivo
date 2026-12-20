//! Resolve libraries in a temporary scope. The source snapshot used for
//! refactoring and normal workspace queries never gains dependency files.
mod links;
mod scope;
use crate::{Content, Libraries, catalog::Catalog};
use anyhow::{Result, ensure};
pub(super) use links::Library;
use rivo_core::{Budget, Project};
use rivo_java::{RefId, Resolver, Snapshot, Source, documentation::AnnotationStyle};
use rivo_syntax::{Expr, Lang, Span, Unit, UseKind};
use serde_json::Value;
use std::{collections::BTreeSet, sync::Arc};

struct Lookup {
    file: u32,
    constructing: bool,
    candidates: BTreeSet<String>,
}

fn lookup(db: &Snapshot, path: &str, line: usize, column: usize) -> Option<Lookup> {
    let file = db.file(path).ok()?;
    let unit = db.unit(file);
    let hit = |s: &Span, n: &str| {
        s.line as usize == line
            && (s.column as usize..s.column as usize + n.encode_utf16().count()).contains(&column)
    };
    let mut candidates = BTreeSet::new();
    let mut constructing = false;
    if let Some((local, reference)) = unit
        .refs
        .iter()
        .enumerate()
        .find(|(_, r)| hit(&r.at, &r.name))
    {
        constructing = reference.kind == UseKind::New;
        let id = RefId {
            file,
            local: local as u32,
        };
        let mut resolver = Resolver::new(db);
        if matches!(reference.kind, UseKind::Type | UseKind::New)
            || (reference.kind == UseKind::Value && reference.name.starts_with(char::is_uppercase))
        {
            candidates.insert(
                resolver
                    .inferred_type(id)
                    .unwrap_or_else(|| reference.name.to_string()),
            );
        } else if reference.receiver == Expr::Unqualified {
            for import in &unit.imports {
                if import.is_static
                    && let Some((owner, name)) = import.path.rsplit_once('.')
                    && (name == "*" || name == reference.name)
                {
                    candidates.insert(owner.to_owned());
                }
            }
        } else if let Some(receiver) = resolver.call_types(id).0 {
            candidates.insert(receiver);
        }
    } else if let Some(import) = unit.imports.iter().find(|i| hit(&i.at, &i.path)) {
        candidates.insert(import.path.clone());
    }
    (!candidates.is_empty() && candidates.len() <= 12).then_some(Lookup {
        file,
        constructing,
        candidates,
    })
}

pub(super) fn qualify(catalog: &Catalog, unit: &Unit, raw: &str) -> BTreeSet<String> {
    qualify_in(unit, raw, |name| catalog.get(name).is_some())
}

fn qualify_in(unit: &Unit, raw: &str, visible: impl Fn(&str) -> bool) -> BTreeSet<String> {
    let name = raw.split(['<', '[', '?']).next().unwrap_or(raw).trim();
    let mut matches = BTreeSet::new();
    for class in [name.to_owned(), format!("{}.{name}", unit.package)] {
        if visible(&class) {
            matches.insert(class);
            return matches;
        }
    }
    for import in &unit.imports {
        if let Some(package) = import.path.strip_suffix(".*") {
            let target = format!("{package}.{name}");
            if visible(&target) {
                matches.insert(target);
            }
        } else if import
            .alias
            .as_deref()
            .or_else(|| import.path.rsplit('.').next())
            == Some(name)
            && visible(&import.path)
        {
            return BTreeSet::from([import.path.clone()]);
        }
    }
    let auto = format!("java.lang.{name}");
    if visible(&auto) {
        matches.insert(auto);
    }
    matches
}

fn library_annotation_style(
    catalog: Option<&Catalog>,
    fqn: &str,
    budget: &Budget,
) -> Option<AnnotationStyle> {
    if matches!(
        fqn,
        "java.lang.Deprecated"
            | "java.lang.FunctionalInterface"
            | "java.lang.SafeVarargs"
            | "java.lang.annotation.Documented"
            | "java.lang.annotation.Inherited"
            | "java.lang.annotation.Repeatable"
            | "java.lang.annotation.Retention"
            | "java.lang.annotation.Target"
    ) {
        return Some(AnnotationStyle {
            documented: true,
            ..Default::default()
        });
    }
    if matches!(
        fqn,
        "java.lang.Override" | "java.lang.SuppressWarnings" | "org.intellij.lang.annotations.Flow"
    ) {
        return Some(AnnotationStyle::default());
    }
    let catalog = catalog?;
    let loc = catalog
        .library_binaries
        .get(fqn)
        .or_else(|| catalog.get(fqn))?;
    let bytes = catalog.archives.content(loc, budget).ok()?;
    if loc.binary() {
        let (header, _, details) = crate::classfile::view::parse(&bytes).ok()?;
        if header.flags & 0x2000 == 0 {
            return Some(AnnotationStyle::default());
        }
        let mut style = AnnotationStyle::default();
        let attrs = details
            .presentation(None, rivo_syntax::Kind::Annotation, 0, &mut 0)
            .ok()?;
        for annotation in attrs.declarations(None) {
            match annotation.name.as_str() {
                "java.lang.annotation.Documented" => style.documented = true,
                "java.lang.annotation.Repeatable" => style.repeatable = true,
                "java.lang.annotation.Target" => {
                    style.type_use = annotation
                        .args
                        .iter()
                        .filter(|arg| arg.name == "value")
                        .flat_map(|arg| arg.elements.iter())
                        .any(|(tag, name)| {
                            *tag == b'e' && name == "java.lang.annotation.ElementType.TYPE_USE"
                        })
                }
                _ => {}
            }
        }
        return Some(style);
    }
    let src = std::str::from_utf8(&bytes).ok()?;
    let unit = rivo_syntax::parse_library(Lang::Java, src, budget).ok()?;
    unit.symbols
        .iter()
        .enumerate()
        .find(|(i, s)| s.kind == rivo_syntax::Kind::Annotation && unit.fqn(*i) == fqn)
        .map(|(_, s)| AnnotationStyle::source(s))
}

fn decode_descriptor_params(descriptor: &str) -> Option<Vec<String>> {
    let mut input = rivo_java_se::descriptor::parameters(descriptor)?;
    let mut out = Vec::new();
    while !input.is_empty() {
        let raw = rivo_java_se::descriptor::take_type(&mut input)?;
        out.push(rivo_java_se::descriptor::decode(raw)?);
    }
    Some(out)
}

impl Libraries {
    /// Plain source directories do not imply a configured SDK in IDEA.
    pub fn source_info(
        &self,
        p: &Project,
        db: &Snapshot,
        d: rivo_java::Definition,
        include_declaration: bool,
        budget: &Budget,
    ) -> Result<Value> {
        let configured = p
            .snapshot(".idea/misc.xml")?
            .is_some_and(|s| s.contains("project-jdk-name"))
            || ["pom.xml", "build.gradle", "build.gradle.kts"]
                .iter()
                .any(|name| p.require_file(name).is_ok());
        let index = if configured {
            Some(self.index(p, budget)?)
        } else {
            None
        };
        if d.parameter.is_none() && db.unit(d.symbol.file).lang == Lang::Java {
            self.snippets.document(db, d.symbol, budget)?;
        }
        let annotation_cache = std::cell::RefCell::new(std::collections::HashMap::new());
        let scope = scope::Scope::new(self, p, db, d.symbol.file, budget);
        let library = links::Library::new(index.as_deref(), &self.sdk, budget).in_scope(&scope);
        let result = db.java_info(
            p,
            d,
            include_declaration,
            budget,
            &library,
            &|fqn| {
                if let Some(&cached) = annotation_cache.borrow().get(fqn) {
                    return cached;
                }
                if annotation_cache.borrow().len() >= 256 || budget.check().is_err() {
                    return None;
                }
                let result = library_annotation_style(index.as_deref(), fqn, budget);
                annotation_cache.borrow_mut().insert(fqn.to_owned(), result);
                result
            },
            &|fqn| scope.contains(fqn),
        )?;
        budget.check()?;
        Ok(result)
    }

    pub fn unresolved_method_info(
        &self,
        p: &Project,
        db: &Snapshot,
        path: &str,
        pos: (usize, usize),
        budget: &Budget,
    ) -> Result<Option<Value>> {
        // Non-Java documents may have a valid cursor and no source index.
        // The caller already validated the path and document bounds.
        let Ok(file) = db.file(path) else {
            return Ok(None);
        };
        if db.unit(file).lang != Lang::Java {
            return Ok(None);
        }
        let index = self.index(p, budget)?;
        let scope = scope::Scope::new(self, p, db, file, budget);
        let library = links::Library::new(Some(&index), &self.sdk, budget).in_scope(&scope);
        db.unresolved_method_info(p, file, pos, &library, budget)
    }

    pub async fn documentation(
        &self,
        p: &Project,
        db: &Snapshot,
        path: &str,
        line: usize,
        column: usize,
        budget: &Budget,
    ) -> Result<Option<Value>> {
        let Some(lookup) = lookup(db, path, line, column) else {
            return Ok(None);
        };
        let (libraries, project, timer) = (self.clone(), p.clone(), budget.clone());
        let release = db.release(lookup.file);
        let constructing = lookup.constructing;
        let current = db.files[lookup.file as usize].clone();
        let unit = current.unit.clone();
        let caller = current.path.clone();
        let contents = tokio::task::spawn_blocking(move || -> Result<_> {
            let index = libraries.index(&project, &timer)?;
            let mut paths = BTreeSet::new();
            for candidate in lookup.candidates {
                paths.extend(qualify(&index, &unit, &candidate));
            }
            ensure!(paths.len() <= 12, "Too many possible library targets");
            // Binary dependencies and their attachments have already been
            // resolved against the caller's compile classpath. A workspace
            // search result must not reintroduce a test or runtime-only JAR.
            let java = unit.lang == Lang::Java;
            let mut plain_dirs = None;
            let mut eligible = Vec::new();
            for name in paths {
                let Some(loc) = index.get(&name) else {
                    continue;
                };
                let root = &index.archives.roots[loc.root];
                if java && !root.sdk() {
                    if loc.binary() || !index.standalone.contains(&name) {
                        continue;
                    }
                    if plain_dirs.is_none() {
                        let model = rivo_project::ProjectModel::discover(&project, &timer)?;
                        let mut allowed = Vec::new();
                        if model.system == rivo_project::BuildSystem::Plain
                            && let Some(module) = model.module_for(std::path::Path::new(&caller))
                        {
                            for dir in ["lib", "libs"] {
                                allowed.push(project.root().join(&module.dir).join(dir));
                            }
                        }
                        plain_dirs = Some(allowed);
                    }
                    if !plain_dirs.as_ref().is_some_and(|dirs| {
                        dirs.iter()
                            .any(|dir| root.path.parent() == Some(dir.as_path()))
                    }) {
                        continue;
                    }
                }
                eligible.push(loc);
            }
            eligible
                .into_iter()
                .map(|loc| {
                    Ok((
                        index.archives.path(loc),
                        Content::load(&loc.entry, index.archives.content(loc, &timer)?)?,
                    ))
                })
                .collect::<Result<Vec<_>>>()
        })
        .await??;
        if contents.is_empty() {
            return Ok(None);
        }
        let mut texts = Vec::new();
        for (path, content) in contents {
            texts.push((path, content.render(budget).await?));
        }
        let timer = budget.clone();
        tokio::task::spawn_blocking(move || -> Result<_> {
            let mut sources = vec![current];
            for (path, text) in &texts {
                let lang = Lang::for_path(path).unwrap_or(Lang::Java);
                sources.push(Source {
                    path: path.clone(),
                    bytes: text.len() as u64,
                    unit: Arc::new(rivo_syntax::parse(lang, text, &timer)?),
                });
            }
            let db = Snapshot::for_navigation(sources, &timer)?;
            let Ok(target) = Resolver::new(&db).at(db.path(0), line, column) else {
                return Ok(None);
            };
            // The archive search can find the class after constructor
            // overload selection failed. A class alone is not evidence that
            // the requested SDK constructor exists for this Java target.
            if target.symbol.file == 0
                || (constructing
                    && db.symbol(target.symbol).kind.is_type()
                    && rivo_java_se::is_platform_type(&db.fqn(target.symbol)))
                || !crate::sdk_docs::visible(
                    db.unit(target.symbol.file),
                    target.symbol.local,
                    release,
                    &timer,
                )?
            {
                return Ok(None);
            }
            let text = &texts[target.symbol.file as usize - 1].1;
            Ok(Some(db.symbol_info_from(text, target, 1)?))
        })
        .await?
    }
}
