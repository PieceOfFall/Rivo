//! Resolve libraries in a temporary scope. The source snapshot used for
//! refactoring and normal workspace queries never gains dependency files.
use crate::{Content, Libraries, catalog::Catalog};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{RefId, Resolver, Snapshot, Source};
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
    let name = raw.split(['<', '[', '?']).next().unwrap_or(raw).trim();
    let mut matches = BTreeSet::new();
    for class in [name.to_owned(), format!("{}.{name}", unit.package)] {
        if catalog.get(&class).is_some() {
            matches.insert(class);
            return matches;
        }
    }
    for import in &unit.imports {
        if let Some(package) = import.path.strip_suffix(".*") {
            let target = format!("{package}.{name}");
            if catalog.get(&target).is_some() {
                matches.insert(target);
            }
        } else if import
            .alias
            .as_deref()
            .or_else(|| import.path.rsplit('.').next())
            == Some(name)
            && catalog.get(&import.path).is_some()
        {
            return BTreeSet::from([import.path.clone()]);
        }
    }
    let auto = format!("java.lang.{name}");
    if catalog.get(&auto).is_some() {
        matches.insert(auto);
    }
    matches
}

fn is_library_annotation_documented(
    catalog: Option<&Catalog>,
    fqn: &str,
    budget: &Budget,
) -> Option<bool> {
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
        return Some(true);
    }
    if matches!(
        fqn,
        "java.lang.Override" | "java.lang.SuppressWarnings" | "org.intellij.lang.annotations.Flow"
    ) {
        return Some(false);
    }
    let catalog = catalog?;
    let loc = catalog
        .library_binaries
        .get(fqn)
        .or_else(|| catalog.get(fqn))?;
    let bytes = catalog.archives.content(loc, budget).ok()?;
    if loc.binary() {
        let (header, _, details) = crate::classfile::view::parse(&bytes).ok()?;
        if header.flags & 0x2000 != 0 {
            return details.is_documented().ok();
        }
        return Some(false);
    }
    let src = std::str::from_utf8(&bytes).ok()?;
    let head = src.split("@interface").next()?;
    Some(head.contains("@Documented") || head.contains("@java.lang.annotation.Documented"))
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

fn extract_source_method_doc(
    src: &str,
    simple_owner: &str,
    method_name: &str,
    param_count: usize,
    budget: &Budget,
) -> Option<(Vec<String>, Option<String>)> {
    let unit = rivo_syntax::parse(Lang::Java, src, budget).ok()?;
    let owner_idx = unit
        .symbols
        .iter()
        .position(|s| s.kind.is_type() && s.name == simple_owner)?;
    let method = unit.symbols.iter().find(|s| {
        s.kind == rivo_syntax::Kind::Method
            && s.owner == Some(owner_idx as u32)
            && s.name == method_name
            && s.params.len() == param_count
            && !s.has_flag("static")
            && !s.has_flag("private")
    })?;
    let param_names = method.params.iter().map(|p| p.name.clone()).collect();
    let raw_doc = rivo_java::documentation::raw(src, method.extent.start as usize)
        .filter(|d| !d.trim().is_empty());
    Some((param_names, raw_doc))
}

fn erase_source_type(
    catalog: &Catalog,
    unit: &Unit,
    type_params: &[String],
    raw_ty: &str,
) -> String {
    let trimmed = raw_ty.trim();
    let (base, is_varargs) = match trimmed.strip_suffix("...") {
        Some(rest) => (rest.trim(), true),
        None => (trimmed, false),
    };
    let mut dims = usize::from(is_varargs);
    let mut core = base;
    while let Some(rest) = core.strip_suffix("[]") {
        dims += 1;
        core = rest.trim();
    }
    let name = core.split('<').next().unwrap_or(core).trim();
    let erased = if matches!(
        name,
        "boolean" | "byte" | "short" | "char" | "int" | "long" | "float" | "double" | "void"
    ) {
        name.to_owned()
    } else if type_params.iter().any(|tp| tp == name) {
        "java.lang.Object".to_owned()
    } else {
        let mut matches = qualify(catalog, unit, name);
        if matches.len() == 1 {
            matches.pop_first().unwrap()
        } else {
            name.to_owned()
        }
    };
    format!("{erased}{}", "[]".repeat(dims))
}

fn external_super_methods(
    catalog: Option<&Catalog>,
    parent_fqns: &[String],
    method_name: &str,
    param_count: usize,
    budget: &Budget,
) -> Vec<rivo_java::documentation::ExternalSuperMethod> {
    let Some(catalog) = catalog else {
        return Vec::new();
    };
    let mut out: Vec<rivo_java::documentation::ExternalSuperMethod> = Vec::new();
    let mut visited = BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    let mut check_object = false;
    for fqn in parent_fqns {
        if fqn == "java.lang.Object" {
            check_object = true;
        } else {
            queue.push_back(fqn.clone());
        }
    }
    if check_object {
        queue.push_back("java.lang.Object".to_owned());
    }
    while let Some(fqn) = queue.pop_front() {
        if budget.check().is_err() || visited.len() >= 64 || !visited.insert(fqn.clone()) {
            continue;
        }
        // Only fall back to `java.lang.Object` when no closer concrete superclass already matched.
        if fqn == "java.lang.Object" && out.iter().any(|e| !e.owner_is_interface) {
            continue;
        }
        let simple = fqn.rsplit('.').next().unwrap_or(fqn.as_str()).to_owned();
        let bin_loc = catalog
            .library_binaries
            .get(&fqn)
            .or_else(|| catalog.get(&fqn).filter(|loc| loc.binary()));
        if let Some(loc) = bin_loc {
            let Ok(bytes) = catalog.archives.content(loc, budget) else {
                continue;
            };
            let mut matched = None;
            let Ok(header) = crate::classfile::declarations(&bytes, |m| {
                if matched.is_some()
                    || m.name != method_name
                    || m.flags & (0x0002 | 0x0008 | 0x0040 | 0x1000) != 0
                {
                    return;
                }
                if let Some(params) = decode_descriptor_params(m.descriptor)
                    && params.len() == param_count
                {
                    matched = Some((m.flags, params));
                }
            }) else {
                continue;
            };
            if let Some((flags, param_types)) = matched {
                let owner_is_interface = header.flags & 0x0200 != 0;
                let method_is_abstract = flags & 0x0400 != 0;
                let (param_names, raw_doc) = catalog
                    .get(&fqn)
                    .filter(|s| !s.binary())
                    .and_then(|s| catalog.archives.content(s, budget).ok())
                    .and_then(|b| String::from_utf8(b).ok())
                    .and_then(|src| {
                        extract_source_method_doc(&src, &simple, method_name, param_count, budget)
                    })
                    .unwrap_or_default();
                out.push(rivo_java::documentation::ExternalSuperMethod {
                    owner_fqn: fqn,
                    owner_simple: simple,
                    owner_is_interface,
                    method_is_abstract,
                    param_types,
                    param_names,
                    raw_doc,
                });
                // Stop climbing along this branch once a direct super-method is found.
                continue;
            }
            for parent in header.parents {
                let next = parent.replace(['/', '$'], ".");
                if next != "java.lang.Object" && !visited.contains(&next) {
                    queue.push_back(next);
                }
            }
            continue;
        }
        // Source-only library/SDK class (e.g. JDK `src.zip`).
        let Some(src_loc) = catalog.get(&fqn).filter(|loc| !loc.binary()) else {
            continue;
        };
        let Ok(bytes) = catalog.archives.content(src_loc, budget) else {
            continue;
        };
        let Ok(src) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let Ok(unit) = rivo_syntax::parse(Lang::Java, src, budget) else {
            continue;
        };
        let Some((owner_idx, owner_sym)) = unit
            .symbols
            .iter()
            .enumerate()
            .find(|(_, s)| s.kind.is_type() && s.name == simple)
        else {
            continue;
        };
        if let Some(method) = unit.symbols.iter().find(|s| {
            s.kind == rivo_syntax::Kind::Method
                && s.owner == Some(owner_idx as u32)
                && s.name == method_name
                && s.params.len() == param_count
                && !s.has_flag("static")
                && !s.has_flag("private")
        }) {
            let owner_is_interface = owner_sym.kind == rivo_syntax::Kind::Interface;
            let method_is_abstract =
                method.has_flag("abstract") || (owner_is_interface && !method.has_flag("default"));
            let mut all_tps = owner_sym.type_params.clone();
            all_tps.extend(method.type_params.iter().cloned());
            let param_types = method
                .params
                .iter()
                .map(|p| erase_source_type(catalog, &unit, &all_tps, &p.ty))
                .collect();
            let param_names = method.params.iter().map(|p| p.name.clone()).collect();
            let raw_doc = rivo_java::documentation::raw(src, method.extent.start as usize)
                .filter(|d| !d.trim().is_empty());
            out.push(rivo_java::documentation::ExternalSuperMethod {
                owner_fqn: fqn,
                owner_simple: simple,
                owner_is_interface,
                method_is_abstract,
                param_types,
                param_names,
                raw_doc,
            });
            continue;
        }
        for parent in &owner_sym.parents {
            let raw = parent.split('<').next().unwrap_or(parent).trim();
            let mut resolved = qualify(catalog, &unit, raw);
            if resolved.len() == 1 {
                let next = resolved.pop_first().unwrap();
                if next != "java.lang.Object" && !visited.contains(&next) {
                    queue.push_back(next);
                }
            }
        }
    }
    out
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
        let documented_cache = std::cell::RefCell::new(std::collections::HashMap::new());
        let file_scope_index: std::cell::RefCell<Option<Option<Arc<crate::checks::index::Index>>>> =
            std::cell::RefCell::new(None);
        let file_path = db.path(d.symbol.file).to_owned();
        db.java_info(
            p,
            d,
            include_declaration,
            budget,
            &|unit, name| {
                let mut targets = qualify(index.as_ref()?, unit, name);
                (targets.len() == 1).then(|| targets.pop_first().unwrap())
            },
            &|_unit, fqn| {
                if let Some(&cached) = documented_cache.borrow().get(fqn) {
                    return cached;
                }
                let result = is_library_annotation_documented(index.as_deref(), fqn, budget);
                documented_cache.borrow_mut().insert(fqn.to_owned(), result);
                result
            },
            &|parents, name, arity| {
                external_super_methods(index.as_deref(), parents, name, arity, budget)
            },
            &|fqn| {
                let mut slot = file_scope_index.borrow_mut();
                if slot.is_none() {
                    let resolved = self.check_classpath(p, budget).ok().and_then(|mut cc| {
                        cc.for_path(p, std::path::Path::new(&file_path), budget)
                            .ok()
                            .flatten()
                    });
                    *slot = Some(resolved);
                }
                slot.as_ref()
                    .and_then(|opt| opt.as_deref())
                    .is_some_and(|idx| idx.locate(fqn).is_some())
            },
        )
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
