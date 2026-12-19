//! Project-wide declarations can be searched without making their methods
//! visible everywhere. Verify the selected archive at each module boundary.
use crate::{CheckClasspath, Libraries, declarations::relative};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{CallKey, Direction, ExternalCall, Snapshot, SymbolId};
use rivo_project::BuildSystem;
use rivo_syntax::Kind;
use std::{collections::HashMap, path::Path};

pub(super) struct Visibility<'a> {
    libraries: &'a Libraries,
    project: &'a Project,
    budget: &'a Budget,
    files: u32,
    sdk: Option<String>,
    platform: Option<super::platform::Session>,
    compiler: Option<CheckClasspath>,
    decisions: HashMap<(u32, u32), bool>,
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
            project,
            budget,
            files: db.files.len() as u32,
            sdk: rivo_toolchain::jdk::java_home()
                .map(|sdk| format!("{}/", relative(project.root(), &sdk))),
            compiler: None,
            platform: None,
            decisions: HashMap::new(),
            lib_targets: Vec::new(),
        }
    }

    pub fn compiler(&mut self) -> Result<&mut CheckClasspath> {
        if self.compiler.is_none() {
            self.compiler = Some(self.libraries.check_classpath(self.project, self.budget)?);
        }
        Ok(self.compiler.as_mut().unwrap())
    }
}

impl rivo_java::CallProvider for Visibility<'_> {
    fn related(
        &mut self,
        db: &Snapshot,
        key: CallKey,
        direction: Direction,
    ) -> Result<Vec<ExternalCall>> {
        use super::library_overrides::{self, LIB_KEY_BIT};
        use super::platform::Query;
        if direction == Direction::Outgoing
            && let CallKey::External(k) = key
            && k & (1 << 31 | 1 << 30) == 0
            && k & LIB_KEY_BIT != 0
        {
            let idx = (k & !LIB_KEY_BIT) as usize;
            let Some(target) = self.lib_targets.get(idx).cloned() else {
                return Ok(vec![]);
            };
            let catalog = self.libraries.index(self.project, self.budget)?;
            return library_overrides::search(
                &catalog,
                self.project,
                &target,
                &mut self.lib_targets,
                self.budget,
            );
        }
        let mut query = Query::Member(key);
        let mut run_platform = true;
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
            let sdk = |m: SymbolId| {
                self.sdk.as_ref().is_some_and(|prefix| {
                    m.file >= self.files && db.path(m.file).starts_with(prefix)
                })
            };
            if direction == Direction::Outgoing {
                let catalog = self.libraries.index(self.project, self.budget)?;
                lib_target = library_overrides::target_from_symbol(db, &catalog, id);
            }
            if !sdk(id) {
                if direction != Direction::Incoming
                    || method.has_flag("static")
                    || method.has_flag("private")
                    || db.files.len() <= self.files as usize
                    || self.sdk.is_none()
                {
                    run_platform = false;
                } else {
                    let r = rivo_java::Resolver::new(db);
                    let mut contracts = Vec::new();
                    for (i, &candidate) in db.named(&method.name).iter().enumerate() {
                        if i % 256 == 0 {
                            self.budget.check()?;
                        }
                        if sdk(candidate) && r.overrides(id, candidate) {
                            contracts.push(candidate);
                        }
                    }
                    if contracts.is_empty() {
                        run_platform = false;
                    } else {
                        query = Query::Contracts(contracts);
                    }
                }
            } else if self.sdk.is_none() {
                run_platform = false;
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
        if let Some(target) = lib_target {
            let catalog = self.libraries.index(self.project, self.budget)?;
            let lib_calls = library_overrides::search(
                &catalog,
                self.project,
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
