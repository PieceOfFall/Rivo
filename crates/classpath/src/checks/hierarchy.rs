//! A declaration resolves its own parents in its source set. The hierarchy
//! of methods is then restricted to the scope of the requesting file.
use super::{CheckClasspath, scope};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_project::{BuildSystem, Module, ProjectModel};
use rivo_toolchain::idea;
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
    sync::Arc,
};

#[derive(Default)]
pub(super) struct Ancestors {
    source: Option<Arc<Snapshot>>,
    // Cleared on each file. Reuse the owner's traversal across its members.
    results: RefCell<HashMap<SymbolId, Option<MemberHierarchy>>>,
}

impl Ancestors {
    pub(super) fn new(model: &ProjectModel, source: &Arc<Snapshot>) -> Self {
        let separate = model.system == BuildSystem::Idea
            && (model.modules.len() > 1
                || model
                    .modules
                    .iter()
                    .any(|m| m.idea.explicit_sources && !m.tests.is_empty()));
        Self {
            source: separate.then(|| source.clone()),
            ..Self::default()
        }
    }
}

#[derive(Clone, Default)]
pub struct MemberHierarchy {
    hidden: Option<Arc<HashSet<u32>>>,
}

impl MemberHierarchy {
    pub fn has_super_signature(&self, resolver: &Resolver<'_>, method: SymbolId) -> bool {
        resolver.has_super_signature(method, |file| {
            self.hidden.as_ref().is_none_or(|set| !set.contains(&file))
        })
    }
}

pub(super) struct SourceScope<'a> {
    module: &'a Module,
    tests: bool,
    modules: BTreeSet<String>,
}

impl SourceScope<'_> {
    pub(super) fn includes(&self, other: &Module, tests: bool) -> bool {
        if tests {
            self.tests && self.module.name == other.name
        } else {
            self.modules.contains(&other.name)
        }
    }
}

impl CheckClasspath {
    /// None means a required parent could not resolve in its declaration
    /// scope. That differs from a resolved parent hidden from the caller.
    pub fn member_hierarchy(
        &self,
        project: &Project,
        r: &Resolver<'_>,
        owner: SymbolId,
        budget: &Budget,
    ) -> Result<Option<MemberHierarchy>> {
        if let Some(result) = self.ancestors.results.borrow().get(&owner) {
            return Ok(result.clone());
        }
        let result = if let Some(source) = &self.ancestors.source {
            self.source_hierarchy(project, r, source, owner, budget)?
        } else {
            r.hierarchy_resolved(owner).then(MemberHierarchy::default)
        };
        let mut cache = self.ancestors.results.borrow_mut();
        if cache.len() < 1024 {
            cache.insert(owner, result.clone());
        }
        Ok(result)
    }

    pub(super) fn source_set(&self, db: &Snapshot, file: u32) -> Option<(&Module, bool)> {
        let path = Path::new(db.path(file));
        let module = self.model.module_for(path)?;
        Some((module, module.is_test_path(path)))
    }

    /// Resolve in the source set of a particular use, without widening
    /// to other project sources when a dependency is missing.
    pub(crate) fn source_visible(
        &self,
        db: &Snapshot,
        from: u32,
        target: u32,
        budget: &Budget,
    ) -> Result<bool> {
        if from == target {
            return Ok(true);
        }
        let Some((module, tests)) = self.source_set(db, from) else {
            return Ok(true);
        };
        let Some((other, other_tests)) = self.source_set(db, target) else {
            return Ok(false);
        };
        self.compile_scope(module, tests, budget)
            .map(|scope| scope.includes(other, other_tests))
    }

    pub(super) fn compile_scope<'a>(
        &self,
        module: &'a Module,
        tests: bool,
        budget: &Budget,
    ) -> Result<SourceScope<'a>> {
        let mut modules = if self.model.system == BuildSystem::Idea {
            idea::compile_modules(&self.model, &module.name, tests, budget)?
        } else {
            self.model.transitive(&module.name, false)?
        };
        // The dependency query excludes its starting module. Resolution
        // also includes that module's own production roots, even in tests.
        modules.insert(module.name.clone());
        Ok(SourceScope {
            module,
            tests,
            modules,
        })
    }

    fn source_hierarchy(
        &self,
        project: &Project,
        active: &Resolver<'_>,
        source: &Arc<Snapshot>,
        owner: SymbolId,
        budget: &Budget,
    ) -> Result<Option<MemberHierarchy>> {
        let Some((module, tests)) = self.source_set(source, owner.file) else {
            return Ok(None);
        };
        let caller = self.compile_scope(module, tests, budget)?;
        let mut hidden = HashSet::new();
        let mut seen = HashSet::new();
        let mut todo = vec![owner];
        while let Some(id) = todo.pop() {
            budget.check()?;
            if !seen.insert(id) {
                continue;
            }
            if seen.len() > 64 {
                return Ok(None);
            }
            let Some((decl, tests)) = self.source_set(source, id.file) else {
                return Ok(None);
            };
            let (origin, overlay);
            // Never let a test-only dependency make a production parent
            // resolve, or remove a non-exported JAR from its declaring module.
            let (context, db) = if decl.name == caller.module.name && tests == caller.tests {
                (&caller, active.db)
            } else {
                origin = self.compile_scope(decl, tests, budget)?;
                overlay = match self.catalog_for(project, decl, tests, budget)? {
                    Some(index) => scope::overlay(
                        &index,
                        project,
                        source,
                        id.file,
                        scope::Purpose::Diagnostics,
                        budget,
                    )?,
                    None => source.clone(),
                };
                (&origin, overlay.as_ref())
            };
            let resolver = Resolver::new(db);
            for (name, parent) in resolver.direct_super_types(id) {
                let Some(parent) = parent else {
                    if !resolver.platform_parent(&name, id.file) {
                        return Ok(None);
                    }
                    continue;
                };
                if parent.file as usize >= source.files.len() {
                    // A binary's signatures and parent declarations belong
                    // to this overlay only. Never publish them in the caller.
                    if !resolver.hierarchy_resolved(parent) {
                        return Ok(None);
                    }
                    continue;
                }
                let Some((base, tests)) = self.source_set(source, parent.file) else {
                    return Ok(None);
                };
                if !context.includes(base, tests) {
                    return Ok(None);
                }
                if !caller.includes(base, tests) {
                    hidden.insert(parent.file);
                }
                todo.push(parent);
            }
        }
        Ok(Some(MemberHierarchy {
            hidden: (!hidden.is_empty()).then(|| Arc::new(hidden)),
        }))
    }
}
