//! Project-wide declarations can be searched without making their methods
//! visible everywhere. Verify the selected archive at each module boundary.
use crate::{CheckClasspath, Libraries, declarations::relative, source_signature::Mirror};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{CallKey, Direction, ExternalCall, Snapshot, SymbolId};
use rivo_project::BuildSystem;
use rivo_syntax::Kind;
use std::{collections::HashMap, path::Path, sync::Arc};

// SDK method IDs are below 850,000. Source-only dependency keys start at
// bit 28. Injected callers have no physical method body to follow.
const SNIPPET_KEYS: std::ops::Range<u32> = 1 << 27..1 << 28;

pub(super) struct Visibility<'a> {
    next_snippet: u32,
    libraries: &'a Libraries,
    catalog: Option<Arc<super::Catalog>>,
    project: &'a Project,
    budget: &'a Budget,
    files: u32,
    sdk: Option<String>,
    platform: Option<super::platform::Session>,
    sources: Option<super::dependencies::Session>,
    compiler: Option<CheckClasspath>,
    decisions: HashMap<(u32, u32), bool>,
    mirrors: HashMap<u32, Option<Mirror>>,
    mirror_bytes: u64,
    lib_targets: Vec<super::library_overrides::LibMethod>,
}

impl<'a> Visibility<'a> {
    pub fn new(
        libraries: &'a Libraries,
        project: &'a Project,
        db: &Snapshot,
        budget: &'a Budget,
    ) -> Self {
        Self {
            libraries,
            catalog: None,
            project,
            budget,
            files: db.files.len() as u32,
            next_snippet: SNIPPET_KEYS.start,
            sdk: rivo_toolchain::jdk::java_home()
                .map(|sdk| format!("{}/", relative(project.root(), &sdk))),
            compiler: None,
            platform: None,
            sources: None,
            decisions: HashMap::new(),
            mirrors: HashMap::new(),
            mirror_bytes: 0,
            lib_targets: Vec::new(),
        }
    }

    fn push_snippet(
        &mut self,
        out: &mut Vec<ExternalCall>,
        host: &str,
        caller: rivo_java::SnippetCaller,
    ) -> Result<()> {
        if let Some(name) = Path::new(host).file_name() {
            ensure!(
                self.next_snippet < SNIPPET_KEYS.end,
                "Too many snippet calls"
            );
            out.push(ExternalCall {
                key: self.next_snippet,
                signature: caller.signature,
                file_path: relative(self.project.root(), &Path::new("/").join(name)),
                usages: caller.usages,
            });
            self.next_snippet += 1;
        }
        Ok(())
    }

    pub fn compiler(&mut self) -> Result<&mut CheckClasspath> {
        if self.compiler.is_none() {
            self.compiler = Some(self.libraries.check_classpath(self.project, self.budget)?);
        }
        Ok(self.compiler.as_mut().unwrap())
    }

    pub fn catalog(&mut self) -> Result<Arc<super::Catalog>> {
        if let Some(catalog) = &self.catalog {
            return Ok(catalog.clone());
        }
        let catalog = self.libraries.index(self.project, self.budget)?;
        self.catalog = Some(catalog.clone());
        Ok(catalog)
    }
}

impl rivo_java::CallProvider for Visibility<'_> {
    fn external_key(&self, key: u32) -> CallKey {
        if let Some(index) = key.checked_sub(super::library_overrides::LIB_KEY_BIT)
            && let Some(id) = self.lib_targets.get(index as usize).and_then(|t| t.binding)
        {
            return CallKey::Symbol(id);
        }
        self.sources
            .as_ref()
            .map_or(CallKey::External(key), |s| s.key(key))
    }

    fn navigation_path(&mut self, db: &Snapshot, id: SymbolId) -> Result<Option<String>> {
        if id.file < self.files || !db.path(id.file).ends_with(".class") {
            return Ok(None);
        }
        let binary = db.unit(id.file);
        let (Some(primary), Some(method)) = (
            binary.binary_source.as_deref(),
            binary.binary_method(id.local),
        ) else {
            return Ok(None);
        };
        let catalog = self.catalog()?;
        if let std::collections::hash_map::Entry::Vacant(slot) = self.mirrors.entry(id.file) {
            let owner = binary.fqn(0);
            let matched = catalog
                .location(&owner)
                .filter(|loc| !catalog.archives.roots[loc.root].sdk())
                .and_then(|loc| catalog.indexed_binary(&owner, &loc))
                .is_some_and(|loc| {
                    let root = &catalog.archives.roots[loc.root];
                    db.path(id.file)
                        == format!(
                            "{}!/{}",
                            relative(self.project.root(), &root.path),
                            loc.entry
                        )
                });
            let mirror = if matched {
                Mirror::lookup(
                    self.project,
                    &catalog,
                    Some(primary),
                    binary.binary_version,
                    &owner,
                    self.budget,
                )?
            } else {
                None
            };
            if let Some(hit) = &mirror {
                self.mirror_bytes += hit.file.bytes;
                ensure!(
                    self.mirror_bytes <= 48 << 20,
                    "Call hierarchy attachment read limit exceeded"
                );
            }
            slot.insert(mirror);
        }
        let member = db.symbol(id);
        Ok(self.mirrors[&id.file].as_ref().and_then(|mirror| {
            mirror
                .method(&catalog, &member.name, member.kind, &method.descriptor)
                .map(|_| mirror.file.path.clone())
        }))
    }

    fn related(
        &mut self,
        db: &Snapshot,
        key: CallKey,
        direction: Direction,
    ) -> Result<Vec<ExternalCall>> {
        use super::library_overrides::{self, LIB_KEY_BIT};
        use super::platform::Query;
        if matches!(key, CallKey::External(id) if SNIPPET_KEYS.contains(&id)) {
            return Ok(Vec::new());
        }
        if direction == Direction::Outgoing
            && let CallKey::External(k) = key
            && k & (1 << 31 | 1 << 30) == 0
            && k & LIB_KEY_BIT != 0
        {
            let idx = (k & !LIB_KEY_BIT) as usize;
            let Some(target) = self.lib_targets.get(idx).cloned() else {
                return Ok(vec![]);
            };
            let catalog = self.catalog()?;
            return library_overrides::search(
                &catalog,
                self.project,
                db,
                &target,
                &mut self.lib_targets,
                self.budget,
            );
        }
        let mut query = Query::Member(key);
        let mut run_sources =
            matches!(key, CallKey::External(k) if super::dependencies::Session::owns(k));
        let mut run_platform = !run_sources;
        let mut lib_target = None;
        if let CallKey::Symbol(id) = key {
            let method = db.symbol(id);
            if method.kind != Kind::Method {
                return Ok(vec![]);
            }
            let is_non_overridable = direction == Direction::Outgoing
                && (["private", "static", "final"]
                    .iter()
                    .any(|flag| method.has_flag(flag))
                    || db
                        .owner_type(id)
                        .is_some_and(|owner| db.symbol(owner).has_flag("final")));
            if is_non_overridable {
                return Ok(vec![]);
            }
            if direction == Direction::Outgoing {
                let catalog = self.catalog()?;
                lib_target = library_overrides::target_from_symbol(db, &catalog, id);
            }
            let sdk = |m: SymbolId| {
                self.sdk.as_ref().is_some_and(|prefix| {
                    m.file >= self.files && db.path(m.file).starts_with(prefix)
                })
            };
            if !sdk(id) {
                run_sources = direction == Direction::Incoming && id.file >= self.files;
                if direction != Direction::Incoming
                    || method.has_flag("static")
                    || method.has_flag("private")
                    || db.files.len() <= self.files as usize
                {
                    run_platform = false;
                } else {
                    let r = rivo_java::Resolver::new(db);
                    let mut contracts = Vec::new();
                    for (i, &candidate) in db.named(&method.name).iter().enumerate() {
                        if i % 256 == 0 {
                            self.budget.check()?;
                        }
                        if candidate.file >= self.files
                            && candidate != id
                            && r.overrides(id, candidate)
                        {
                            // A deepest super method can have references in
                            // any library, including when declared in the SDK.
                            run_sources = true;
                            if sdk(candidate) {
                                contracts.push(candidate);
                            }
                        }
                    }
                    if contracts.is_empty() {
                        run_platform = false;
                    } else {
                        query = Query::Contracts(id, contracts);
                    }
                }
            } else {
                run_sources = direction == Direction::Incoming;
            }
        }
        let mut out = if run_platform {
            if self.platform.is_none() {
                self.platform = Some(super::platform::Session::new(
                    self.libraries,
                    self.project,
                    direction,
                    self.budget,
                )?);
            }
            self.platform.as_ref().unwrap().related(
                db,
                query,
                direction,
                self.project,
                self.budget,
            )?
        } else {
            Vec::new()
        };
        if direction == Direction::Incoming
            && let CallKey::Symbol(target) = key
        {
            for caller in self.libraries.snippets.project(db, target, self.budget)? {
                if self.visible(
                    db,
                    target,
                    SymbolId {
                        file: caller.file,
                        local: 0,
                    },
                )? {
                    self.push_snippet(&mut out, db.path(caller.file), caller)?;
                }
            }
            if run_platform && let Some(session) = &self.platform {
                let rows =
                    session.snippet_callers(db, target, &self.libraries.snippets, self.budget)?;
                for (path, caller) in rows {
                    self.push_snippet(&mut out, &path, caller)?;
                }
            }
        }
        if run_sources {
            if self.sources.is_none() {
                self.sources = Some(super::dependencies::Session::new(
                    self.catalog()?,
                    self.budget,
                )?);
            }
            out.extend(self.sources.as_mut().unwrap().callers(
                db,
                key,
                self.project,
                self.budget,
            )?);
        }
        if let Some(target) = lib_target {
            let catalog = self.catalog()?;
            let lib_calls = library_overrides::search(
                &catalog,
                self.project,
                db,
                &target,
                &mut self.lib_targets,
                self.budget,
            )?;
            out.extend(lib_calls);
        }
        Ok(out)
    }

    fn visible(&mut self, db: &Snapshot, a: SymbolId, b: SymbolId) -> Result<bool> {
        let (source, library) = match (a.file < self.files, b.file < self.files) {
            (true, false) => (a.file, b),
            (false, true) => (b.file, a),
            _ => return Ok(true),
        };
        let key = (source, library.file);
        if let Some(ok) = self.decisions.get(&key) {
            return Ok(*ok);
        }
        self.budget.check()?;
        let path = db.path(library.file);
        if self
            .sdk
            .as_ref()
            .is_some_and(|prefix| path.starts_with(prefix))
        {
            return Ok(true);
        }
        let project = self.project;
        let budget = self.budget;
        let cp = self.compiler()?;
        let allowed = if !path.ends_with(".class") && cp.model().system == BuildSystem::Plain {
            // A plain lib/ directory may contain only a source archive.
            true
        } else if let Some(index) = cp.for_path(project, Path::new(db.path(source)), budget)? {
            let owner = if db.symbol(library).kind.is_type() {
                library
            } else {
                db.owner_type(library).unwrap_or(library)
            };
            index.locate(&db.fqn(owner)).is_some_and(|loc| {
                let archive = &index.archives.roots[loc.root].path;
                path.strip_prefix(&relative(project.root(), archive))
                    .is_some_and(|rest| rest.starts_with("!/"))
            })
        } else {
            false
        };
        if self.decisions.len() < 8192 {
            self.decisions.insert(key, allowed);
        }
        Ok(allowed)
    }
}
