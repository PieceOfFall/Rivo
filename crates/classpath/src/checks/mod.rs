//! Read-only Java compilation context. The project snapshot stays available
//! to search and refactoring unchanged, including during a multi-file check.
mod directory;
mod docs;
pub use docs::{DocAccess, DocLinks, DocResolution, ValueError};
mod hierarchy;
pub use hierarchy::MemberHierarchy;
pub(super) mod index;
pub(super) use index::Cache;
mod paths;
mod scope;

use crate::Libraries;
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use rivo_project::ProjectModel;
use rivo_syntax::Lang;
use rivo_toolchain::gradle;
use std::{path::Path, sync::Arc};

/// One request may cross module and main/test boundaries. Remember only its
/// last source set, including an empty one, to amortize classpath discovery.
pub struct CheckClasspath {
    libraries: Libraries,
    model: ProjectModel,
    imported: Option<gradle::Model>,
    last: Option<Selection>,
    ancestors: hierarchy::Ancestors,
    doc_source: Option<Arc<Snapshot>>,
    nonnull_cache:
        std::cell::RefCell<std::collections::HashMap<(String, String, String, usize), bool>>,
}

struct Selection {
    module: String,
    tests: bool,
    catalog: Option<Arc<index::Index>>,
}

impl Libraries {
    pub fn check_classpath(&self, project: &Project, budget: &Budget) -> Result<CheckClasspath> {
        let (model, imported) = gradle::workspace(project, budget)?;
        Ok(CheckClasspath {
            libraries: self.clone(),
            model,
            imported,
            last: None,
            ancestors: Default::default(),
            doc_source: None,
            nonnull_cache: std::cell::RefCell::new(std::collections::HashMap::new()),
        })
    }
}

impl CheckClasspath {
    pub(super) fn active(&self) -> Option<&index::Index> {
        self.last.as_ref()?.catalog.as_deref()
    }

    pub fn model(&self) -> &ProjectModel {
        &self.model
    }

    /// A single module-info.java in the selected production or test
    /// roots. Do not mix descriptors from the two source sets.
    pub fn module_descriptor(&self, db: &Snapshot, file: u32) -> Option<u32> {
        let path = Path::new(db.path(file));
        let module = self.model().module_for(path)?;
        let roots = if module.is_test_path(path) {
            &module.tests
        } else {
            &module.sources
        };
        let mut candidates = roots.iter().filter_map(|root| {
            let path = match root.as_str() {
                "" | "." => "module-info.java".to_owned(),
                _ => format!("{}/module-info.java", root.trim_end_matches('/')),
            };
            db.file(&path).ok()
        });
        let first = candidates.next()?;
        candidates.all(|id| id == first).then_some(first)
    }

    /// A library ABI attached to the snapshot is outside module content,
    /// even when the module owns the whole project directory.
    pub fn in_module_source(&self, db: &Snapshot, file: u32, other: u32) -> bool {
        if db.unit(other).binary_version.is_some() {
            return false;
        }
        let path = Path::new(db.path(other));
        let Some(owner) = self.model.module_for(path) else {
            return false;
        };
        self.model
            .module_for(Path::new(db.path(file)))
            .is_some_and(|m| std::ptr::eq(m, owner))
            && owner
                .sources
                .iter()
                .chain(&owner.tests)
                .any(|root| root == "." || path.starts_with(root))
    }

    pub fn contains_class(&self, fqn: &str) -> bool {
        self.active().is_some_and(|idx| idx.locate(fqn).is_some())
    }

    /// ConstantValue from the declaration visible to this source set.
    /// Do not load a different class with the same name from allScope.
    pub fn constant_literal(
        &self,
        owner: &str,
        field: &str,
        budget: &Budget,
    ) -> Result<Option<String>> {
        budget.check()?;
        let Some(index) = self.active() else {
            return Ok(None);
        };
        let Some(loc) = index.locate(owner).filter(|loc| loc.binary()) else {
            return Ok(None);
        };
        let bytes = index.archives.content(&loc, budget)?;
        let (_, members, details) = crate::classfile::view::parse(&bytes)?;
        for (n, member) in members.iter().enumerate() {
            if n.is_multiple_of(128) {
                budget.check()?;
            }
            if member.name == field && !member.descriptor.starts_with('(') {
                return Ok(details
                    .members
                    .get(n)
                    .and_then(|info| info.constant)
                    .and_then(|constant| details.doc_literal(constant, member.descriptor)));
            }
        }
        Ok(None)
    }

    /// Lazily prove via JVMS §6 bytecode analysis (`NonNullInAnalysis`) whether
    /// parameter `param_idx` of a binary library method unconditionally throws
    /// when `null` is passed. Bounded and memoized per active module classpath.
    pub fn is_binary_param_not_null(
        &self,
        owner_fqn: &str,
        method_name: &str,
        param_types: &[String],
        param_idx: usize,
        budget: &Budget,
    ) -> bool {
        let Some(index) = self.active() else {
            return false;
        };
        let Some(loc) = index.locate(owner_fqn) else {
            return false;
        };
        if !loc.binary() {
            return false;
        }
        let Ok(bytes) = index.archives.content(&loc, budget) else {
            return false;
        };
        let Ok((header, members, _)) = crate::classfile::view::parse(&bytes) else {
            return false;
        };
        let mut matched_desc = None;
        for m in &members {
            if m.name == method_name
                && m.descriptor.starts_with('(')
                && descriptor_matches_params(m.descriptor, param_types)
            {
                matched_desc = Some(m.descriptor.to_owned());
                break;
            }
        }
        let Some(desc) = matched_desc else {
            return false;
        };
        self.analyze_binary_param_not_null(header.name, method_name, &desc, param_idx, 0, budget)
    }

    fn analyze_binary_param_not_null(
        &self,
        owner_internal: &str,
        method_name: &str,
        descriptor: &str,
        param_idx: usize,
        depth: u8,
        budget: &Budget,
    ) -> bool {
        if depth > 8 || budget.check().is_err() {
            return false;
        }
        let key = (
            owner_internal.to_owned(),
            method_name.to_owned(),
            descriptor.to_owned(),
            param_idx,
        );
        if let Some(&cached) = self.nonnull_cache.borrow().get(&key) {
            return cached;
        }
        // Insert `false` eagerly to break recursion cycles.
        if self.nonnull_cache.borrow().len() < 4096 {
            self.nonnull_cache.borrow_mut().insert(key.clone(), false);
        }
        let Some(index) = self.active() else {
            return false;
        };
        // Walk superclass chain if an inherited `invokevirtual` method is declared on a parent.
        let mut cur_internal = owner_internal.to_owned();
        let mut result = false;
        for _ in 0..8 {
            if cur_internal == "java/lang/Object" || budget.check().is_err() {
                break;
            }
            let fqn = cur_internal.replace(['/', '$'], ".");
            let Some(loc) = index.locate(&fqn) else {
                break;
            };
            if !loc.binary() {
                break;
            }
            let Ok(bytes) = index.archives.content(&loc, budget) else {
                break;
            };
            let Ok((header, members, details)) = crate::classfile::view::parse(&bytes) else {
                break;
            };
            if let Some((idx, member)) = members
                .iter()
                .enumerate()
                .find(|(_, m)| m.name == method_name && m.descriptor == descriptor)
            {
                if let Some(info) = details.members.get(idx) {
                    result = crate::classfile::nullity::is_param_not_null(
                        member,
                        info,
                        &details,
                        param_idx,
                        depth,
                        &mut |callee_owner, callee_name, callee_desc, callee_arg, next_depth| {
                            self.analyze_binary_param_not_null(
                                callee_owner,
                                callee_name,
                                callee_desc,
                                callee_arg,
                                next_depth,
                                budget,
                            )
                        },
                    );
                }
                break;
            }
            let Some(&super_internal) = header.parents.first() else {
                break;
            };
            cur_internal = super_internal.to_owned();
        }
        if self.nonnull_cache.borrow().len() <= 4096 {
            self.nonnull_cache.borrow_mut().insert(key, result);
        }
        result
    }

    /// Compute IDEA's `GlobalSearchScope.moduleWithDependentsScope` directory
    /// prefixes for a file in a multi-module project (`None` for single-module).
    pub fn module_with_dependents_dirs(&self, containing_path: &str) -> Option<Vec<String>> {
        if self.model.modules.len() <= 1 {
            return None;
        }
        let owner = self.model.module_for(Path::new(containing_path))?;
        if owner.dir.is_empty() {
            return None;
        }
        let mut included = self.model.transitive(&owner.name, true).unwrap_or_default();
        included.insert(owner.name.clone());
        let dirs: Vec<String> = self
            .model
            .modules
            .iter()
            .filter(|m| included.contains(&m.name) && !m.dir.is_empty())
            .map(|m| format!("{}/", m.dir.trim_end_matches('/')))
            .collect();
        (!dirs.is_empty()).then_some(dirs)
    }

    /// Read JVMS 4.7.22 `AnnotationDefault` values for a compiled `@interface`
    /// on the active module's classpath.
    pub fn annotation_defaults(&self, fqn: &str, budget: &Budget) -> Result<Vec<(String, String)>> {
        let Some(index) = self.active() else {
            return Ok(Vec::new());
        };
        let Some(loc) = index.locate(fqn) else {
            return Ok(Vec::new());
        };
        if !loc.binary() {
            return Ok(Vec::new());
        }
        let bytes = index.archives.content(&loc, budget)?;
        let Ok((_, members, details)) = crate::classfile::view::parse(&bytes) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for (member, info) in members.iter().zip(&details.members) {
            if let Some(raw) = info.annotation_default
                && let Ok(val) = details.display_default(raw)
            {
                out.push((member.name.to_owned(), val));
            }
        }
        Ok(out)
    }

    /// Check whether `package-info.class` in the same archive root as `type_fqn`
    /// carries a container non-null annotation such as JSpecify `@NullMarked` or
    /// Spring `@NonNullApi`, returning the presentable annotation simple name.
    pub fn package_nullability(&self, type_fqn: &str, budget: &Budget) -> Result<Option<String>> {
        let Some(index) = self.active() else {
            return Ok(None);
        };
        let Some(loc) = index.locate(type_fqn) else {
            return Ok(None);
        };
        if !loc.binary() {
            return Ok(None);
        }
        let pkg_entry = match loc.entry.rsplit_once('/') {
            Some((dir, _)) => format!("{dir}/package-info.class"),
            None => "package-info.class".into(),
        };
        let pkg_loc = crate::archive::Location {
            root: loc.root,
            entry: pkg_entry,
        };
        let Ok(bytes) = index.archives.content(&pkg_loc, budget) else {
            return Ok(None);
        };
        let Ok((_, _, details)) = crate::classfile::view::parse(&bytes) else {
            return Ok(None);
        };
        let mut expanded = 0usize;
        let Ok(attrs) = details.presentation(None, rivo_syntax::Kind::Class, 0, &mut expanded)
        else {
            return Ok(None);
        };
        for attr in attrs.declarations(None) {
            match attr.name.as_str() {
                "org.jspecify.annotations.NullMarked" => return Ok(Some("NullMarked".into())),
                "org.springframework.lang.NonNullApi" => return Ok(Some("NonNullApi".into())),
                "javax.annotation.ParametersAreNonnullByDefault" => {
                    return Ok(Some("ParametersAreNonnullByDefault".into()));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    pub fn for_file(
        &mut self,
        project: &Project,
        db: &Arc<Snapshot>,
        file: u32,
        budget: &Budget,
    ) -> Result<Arc<Snapshot>> {
        self.ancestors = hierarchy::Ancestors::new(&self.model, db);
        self.doc_source = (!db.unit(file).doc_references.is_empty()).then(|| db.clone());
        self.overlay(project, db, file, scope::Purpose::Diagnostics, budget)
    }

    pub(crate) fn for_calls(
        &mut self,
        project: &Project,
        db: &Arc<Snapshot>,
        file: u32,
        parents_only: bool,
        budget: &Budget,
    ) -> Result<Arc<Snapshot>> {
        let purpose = if parents_only {
            scope::Purpose::Override
        } else {
            scope::Purpose::CallSite
        };
        self.overlay(project, db, file, purpose, budget)
    }

    fn overlay(
        &mut self,
        project: &Project,
        db: &Arc<Snapshot>,
        file: u32,
        purpose: scope::Purpose,
        budget: &Budget,
    ) -> Result<Arc<Snapshot>> {
        let unit = db.unit(file);
        if unit.lang != Lang::Java || !unit.diagnostics.is_empty() {
            return Ok(db.clone());
        }
        let Some(index) = self.for_path(project, Path::new(db.path(file)), budget)? else {
            return Ok(db.clone());
        };
        scope::overlay(&index, project, db, file, purpose, budget)
    }

    fn catalog_for(
        &self,
        project: &Project,
        module: &rivo_project::Module,
        tests: bool,
        budget: &Budget,
    ) -> Result<Option<Arc<index::Index>>> {
        let roots = self.roots(project, module, tests, budget)?;
        if roots.is_empty() {
            Ok(None)
        } else {
            self.libraries.compile_index(roots, budget).map(Some)
        }
    }

    pub(super) fn for_path(
        &mut self,
        project: &Project,
        path: &Path,
        budget: &Budget,
    ) -> Result<Option<Arc<index::Index>>> {
        let Some(module) = self.model.module_for(path) else {
            return Ok(None);
        };
        let tests = if let Some(imported) = &self.imported {
            let Ok((selected, tests)) = imported.source_set(&project.root().join(path)) else {
                return Ok(None);
            };
            if selected.key() != module.name {
                return Ok(None);
            }
            tests
        } else {
            module.is_test_path(path)
        };
        if !self
            .last
            .as_ref()
            .is_some_and(|s| s.module == module.name && s.tests == tests)
        {
            let catalog = self.catalog_for(project, module, tests, budget)?;
            self.last = Some(Selection {
                module: module.name.clone(),
                tests,
                catalog,
            });
            self.nonnull_cache.borrow_mut().clear();
        }
        Ok(self.last.as_ref().and_then(|s| s.catalog.clone()))
    }
}

fn descriptor_matches_params(desc: &str, param_types: &[String]) -> bool {
    let Some(mut params) = rivo_java_se::descriptor::parameters(desc) else {
        return false;
    };
    let mut idx = 0usize;
    while !params.is_empty() {
        let Some(raw) = rivo_java_se::descriptor::take_type(&mut params) else {
            return false;
        };
        let Some(decoded) = rivo_java_se::descriptor::decode(raw) else {
            return false;
        };
        let Some(expected) = param_types.get(idx) else {
            return false;
        };
        let exp_erased = expected
            .split('<')
            .next()
            .unwrap_or(expected)
            .replace("...", "[]");
        if decoded != exp_erased && decoded.rsplit('.').next() != exp_erased.rsplit('.').next() {
            return false;
        }
        idx += 1;
    }
    idx == param_types.len()
}
