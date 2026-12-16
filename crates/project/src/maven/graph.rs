//! Breadth-first mediation keeps the nearest version, then the first
//! declaration at that depth. A path exclusion applies to that branch only.
use super::{
    coordinates::{Edge, Key, excludes, file, segment},
    descriptors::{Descriptor, Managed},
    resolver::{Location, Resolver, Stamp},
};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    sync::Arc,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Classpath {
    Compile,
    Runtime,
    Test,
}

impl Classpath {
    fn scope(self, declared: &str, parent: Option<&'static str>) -> Option<&'static str> {
        let scope = match (parent, declared) {
            (None, "compile") | (Some("compile"), "compile") => "compile",
            (None, "provided") => "provided",
            (None, "test") => "test",
            (None, "runtime") | (Some("compile"), "runtime") => "runtime",
            (Some(inherited), "compile" | "runtime") => inherited,
            _ => return None,
        };
        match (self, scope) {
            (Self::Compile, "runtime" | "test") | (Self::Runtime, "provided" | "test") => None,
            _ => Some(scope),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Artifact {
    pub module: String,
    pub name: String,
    pub version: String,
    pub classifier: Option<String>,
    pub scope: &'static str,
    pub path: Vec<String>,
    pub depth: usize,
    pub managed_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relocated_from: Option<String>,
    pub descriptor_available: bool,
    pub jar_available: bool,
}
impl Artifact {
    pub fn archive(&self, sources: bool) -> Option<PathBuf> {
        let classifier = if sources {
            if self.classifier.is_some() {
                return None;
            }
            Some("sources")
        } else {
            self.classifier.as_deref()
        };
        file(&self.name, &self.version, classifier, "jar")
    }
}

/// A library supplied by a sibling module. The build file identifies the
/// module even if more than one artifact has the same simple name.
pub struct ReactorOutput {
    pub module: String,
    pub build_file: PathBuf,
    pub tests: bool,
}

#[derive(Default)]
pub struct Resolution {
    pub reactor_outputs: Vec<ReactorOutput>,
    pub artifacts: Vec<Artifact>,
    pub warnings: BTreeSet<String>,
    pub incomplete: bool,
    pub unresolved_management: usize,
    pub(super) inputs: BTreeMap<Location, Stamp>,
    archives: BTreeMap<PathBuf, bool>,
}
impl Resolution {
    /// Estimate retained graph data for the caller's cache budget. Include
    /// evidence paths and absent inputs, which can dwarf the selected JARs.
    pub fn retained_bytes(&self) -> usize {
        let mut bytes = size_of::<Self>()
            + self.artifacts.capacity() * size_of::<Artifact>()
            + self.reactor_outputs.capacity() * size_of::<ReactorOutput>();
        for item in &self.artifacts {
            bytes += item.module.capacity() + item.name.capacity() + item.version.capacity();
            bytes += [&item.classifier, &item.managed_by, &item.relocated_from]
                .into_iter()
                .flatten()
                .map(String::capacity)
                .sum::<usize>();
            bytes += item.path.capacity() * size_of::<String>()
                + item.path.iter().map(String::capacity).sum::<usize>();
        }
        for output in &self.reactor_outputs {
            bytes += output.module.capacity() + output.build_file.capacity();
        }
        for warning in &self.warnings {
            bytes += 2 * size_of::<String>() + warning.capacity();
        }
        for location in self.inputs.keys() {
            let (Location::Local(path) | Location::Reactor(path)) = location;
            bytes += 2 * size_of::<(Location, Stamp)>() + path.capacity();
        }
        for path in self.archives.keys() {
            bytes += 2 * size_of::<(PathBuf, bool)>() + path.capacity();
        }
        bytes
    }

    pub fn current(&self, project: &Project, repo: &Project, budget: &Budget) -> Result<bool> {
        for (location, previous) in &self.inputs {
            budget.check()?;
            if location.stamp(project, Some(repo)) != *previous {
                return Ok(false);
            }
        }
        for (path, available) in &self.archives {
            budget.check()?;
            if repo.require_file(path).is_ok() != *available {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

struct Frame {
    pom: Arc<Descriptor>,
    path: Vec<String>,
    scope: Option<&'static str>,
    exclusions: Arc<BTreeSet<String>>,
}
struct Selected {
    version: String,
    visited: Vec<Arc<BTreeSet<String>>>,
    index: Option<usize>,
}

fn version<'a>(
    edge: &'a Edge,
    root: Option<&'a Managed>,
    local: Option<&'a Managed>,
    direct: bool,
) -> Option<(&'a str, Option<&'a str>)> {
    let explicit = edge.version.as_deref().map(|v| (v, None));
    let managed = |m: &'a Managed| {
        m.edge
            .version
            .as_deref()
            .map(|v| (v, Some(m.source.as_str())))
    };
    if direct {
        explicit.or_else(|| root.and_then(managed))
    } else {
        root.and_then(managed)
            .or(explicit)
            .or_else(|| local.and_then(managed))
    }
}

struct Target {
    key: Key,
    version: String,
    from: Option<String>,
    pom: Option<Arc<Descriptor>>,
}

impl Target {
    fn find(r: &mut Resolver<'_>, original: &Key, version: &str) -> Result<Option<Self>> {
        let mut key = original.clone();
        let mut selected = version.to_owned();
        let mut visited = BTreeSet::new();
        loop {
            let pom = r.lookup(&key.name, &selected)?;
            let Some((name, next)) = pom.as_ref().and_then(|p| p.relocation.as_ref()) else {
                let from = (!visited.is_empty()).then(|| format!("{}:{version}", original.name));
                return Ok(Some(Self {
                    key,
                    version: selected,
                    from,
                    pom,
                }));
            };
            if visited.len() >= 16 || !visited.insert((key.name.clone(), selected)) {
                r.warn(format!(
                    "Cyclic or too deep Maven relocation from {}",
                    original.name
                ));
                return Ok(None);
            }
            key.name.clone_from(name);
            selected = next.clone();
        }
    }
}

pub(super) fn resolve(
    r: &mut Resolver<'_>,
    root: Arc<Descriptor>,
    module: &str,
    scope: Classpath,
) -> Result<()> {
    let mut selected = BTreeMap::<Key, Selected>::new();
    let mut queue = VecDeque::from([Frame {
        pom: root.clone(),
        path: vec![root.gav.clone()],
        scope: None,
        exclusions: Arc::default(),
    }]);
    while let Some(frame) = queue.pop_front() {
        r.budget.check()?;
        ensure!(
            frame.path.len() <= 64,
            "Maven dependency path exceeds 64 levels"
        );
        for (declared, optional) in &frame.pom.unresolved {
            if (!optional || frame.scope.is_none()) && scope.scope(declared, frame.scope).is_some()
            {
                r.warn(format!(
                    "Unresolved dependency declaration in {}",
                    frame.pom.gav
                ));
                break;
            }
        }
        for edge in &frame.pom.dependencies {
            r.budget.check()?;
            r.work += 1;
            ensure!(
                r.work <= 200_000,
                "Maven dependency traversal exceeds limit"
            );
            let direct = frame.scope.is_none();
            let key = &edge.key;
            if (!direct && edge.optional) || excludes(&frame.exclusions, &key.name) {
                continue;
            }
            let managed = root.managed.get(key).map(Arc::as_ref);
            let local = frame.pom.managed.get(key).map(Arc::as_ref);
            let declared = edge.scope.as_deref();
            let local_scope = local.and_then(|m| m.edge.scope.as_deref());
            // Maven's dependency selector removes private edges before the
            // consumer's dependency management can replace an incoming scope.
            if !direct
                && matches!(
                    declared.or(local_scope),
                    Some("provided" | "test" | "system")
                )
            {
                continue;
            }
            let root_scope = managed.and_then(|m| m.edge.scope.as_deref());
            let declared = if direct {
                declared.or(root_scope)
            } else {
                root_scope.or(declared).or(local_scope)
            };
            let Some(child_scope) = scope.scope(declared.unwrap_or("compile"), frame.scope) else {
                continue;
            };
            let Some((v, source)) =
                version(edge, managed, local, direct).filter(|(v, _)| segment(v))
            else {
                r.warn(format!(
                    "No exact version for {} in {}",
                    key.name, frame.pom.gav
                ));
                continue;
            };
            if selected.get(key).is_some_and(|old| old.version != v) {
                continue;
            }
            let Some(target) = Target::find(r, key, v)? else {
                continue;
            };
            let key = &target.key;
            let v = target.version.as_str();
            let gav = format!("{}:{v}", key.name);
            if frame.path.contains(&gav) {
                continue;
            }
            let mut blocked = frame.exclusions.clone();
            for rules in std::iter::once(&edge.exclusions)
                .chain(local.into_iter().map(|m| &m.edge.exclusions))
                .chain(managed.into_iter().map(|m| &m.edge.exclusions))
            {
                if !rules.is_empty() {
                    Arc::make_mut(&mut blocked).extend(rules.iter().cloned());
                    ensure!(
                        blocked.len() <= 1024,
                        "Too many transitive Maven exclusions"
                    );
                }
            }
            let first = !selected.contains_key(key);
            let winner = selected.entry(key.clone()).or_insert_with(|| Selected {
                version: v.to_owned(),
                visited: vec![],
                index: None,
            });
            if winner.version != v {
                continue;
            }
            if child_scope == "compile"
                && let Some(index) = winner.index
            {
                r.result.artifacts[index].scope = "compile";
            }
            if winner.visited.iter().any(|seen| seen.is_subset(&blocked)) {
                continue;
            }
            ensure!(
                winner.visited.len() < 32,
                "Too many alternate Maven dependency paths"
            );
            winner.visited.push(blocked.clone());
            let reactor = r.reactor.get(&gav);
            if let Some(file) = reactor
                && first
                && key.library()
            {
                ensure!(
                    r.result.reactor_outputs.len() < 16_384,
                    "Too many reactor outputs"
                );
                if matches!(key.classifier.as_deref(), None | Some("tests")) {
                    r.result.reactor_outputs.push(ReactorOutput {
                        module: module.to_owned(),
                        build_file: file.clone(),
                        tests: key.classifier.is_some(),
                    });
                } else {
                    r.result.incomplete = true;
                }
            }
            let pom = target.pom;
            let mut path = frame.path.clone();
            path.push(gav);
            if reactor.is_none() && first && key.library() {
                let mut item = Artifact {
                    module: module.to_owned(),
                    name: key.name.clone(),
                    version: v.to_owned(),
                    classifier: key.classifier.clone(),
                    scope: child_scope,
                    depth: path.len() - 1,
                    path: path.clone(),
                    managed_by: source.map(str::to_owned),
                    relocated_from: target.from,
                    descriptor_available: pom.is_some(),
                    jar_available: false,
                };
                if let Some(file) = item.archive(false) {
                    item.jar_available = *r.result.archives.entry(file).or_insert_with_key(|f| {
                        r.repository
                            .is_some_and(|repo| repo.require_file(f).is_ok())
                    });
                }
                r.result.incomplete |= !item.jar_available;
                ensure!(
                    r.result.artifacts.len() < 16_384,
                    "Too many Maven artifacts"
                );
                winner.index = Some(r.result.artifacts.len());
                r.result.artifacts.push(item);
            }
            if let Some(pom) = pom
                && (!pom.dependencies.is_empty() || !pom.unresolved.is_empty())
            {
                ensure!(queue.len() < 8192, "Maven dependency queue exceeds limit");
                queue.push_back(Frame {
                    pom,
                    path,
                    scope: Some(child_scope),
                    exclusions: blocked,
                });
            }
        }
    }
    Ok(())
}
