//! Bounded offline Maven views shared by explicit dependency reports and
//! archive discovery. Never publish a partial graph after cancellation.
use super::{
    Libraries,
    roots::{Kind, Roots},
};
use anyhow::{Context, Result};
use rivo_core::{Budget, Project};
use rivo_project::{
    ProjectModel,
    maven::{self, Classpath, Resolution},
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

/// A sibling's coordinate can shadow a repository dependency even when
/// its POM did not participate in the previous module-specific graph.
fn reactor_key(model: &ProjectModel) -> blake3::Hash {
    let mut hash = blake3::Hasher::new();
    for m in &model.modules {
        for s in [&m.build_file, &m.name]
            .into_iter()
            .map(String::as_str)
            .chain([
                m.group.as_deref().unwrap_or(""),
                m.version.as_deref().unwrap_or(""),
            ])
        {
            hash.update(&(s.len() as u64).to_le_bytes());
            hash.update(s.as_bytes());
        }
    }
    hash.finalize()
}

// Switching between several modules should not re-read all their POMs.
// Retain more small graphs, with a separate limit on total graph data.
const MAX_GRAPHS: usize = 16;
const MAX_GRAPH_BYTES: usize = 16 << 20;

struct Cached {
    bytes: usize,
    reactor: blake3::Hash,
    archives: Option<Vec<(PathBuf, Kind)>>,
    project: PathBuf,
    repo: PathBuf,
    module: Option<String>,
    scope: Classpath,
    graph: Arc<Resolution>,
    last_used: Instant,
}

#[derive(Default)]
pub(super) struct Cache(VecDeque<Cached>);

impl Cache {
    fn get(
        &mut self,
        project: &Project,
        model: &ProjectModel,
        repo: &Project,
        module: Option<&str>,
        scope: Classpath,
        budget: &Budget,
    ) -> Result<Arc<Resolution>> {
        budget.check()?;
        if let Some(n) = self.0.iter().position(|item| {
            item.project == project.root()
                && item.repo == repo.root()
                && item.module.as_deref() == module
                && item.scope == scope
        }) {
            let mut hit = self.0.remove(n).unwrap();
            if hit.reactor == reactor_key(model) && hit.graph.current(project, repo, budget)? {
                let result = hit.graph.clone();
                hit.last_used = Instant::now();
                self.0.push_front(hit);
                return Ok(result);
            }
        }
        let graph = Arc::new(maven::resolve(
            project,
            model,
            Some(repo),
            module,
            scope,
            budget,
        )?);
        let bytes = graph.retained_bytes();
        if graph.artifacts.len() <= 4096 && bytes <= MAX_GRAPH_BYTES {
            self.0.push_front(Cached {
                bytes,
                reactor: reactor_key(model),
                archives: None,
                project: project.root().into(),
                repo: repo.root().into(),
                module: module.map(str::to_owned),
                scope,
                graph: graph.clone(),
                last_used: Instant::now(),
            });
            self.0.truncate(MAX_GRAPHS);
            let mut used = self.0.iter().map(|item| item.bytes).sum::<usize>();
            while used > MAX_GRAPH_BYTES {
                if let Some(old) = self.0.pop_back() {
                    used -= old.bytes;
                } else {
                    break;
                }
            }
        }
        Ok(graph)
    }

    pub fn release_if_idle(&mut self, duration: Duration) {
        self.0.retain(|item| item.last_used.elapsed() < duration);
    }
}

impl Libraries {
    pub fn maven(
        &self,
        project: &Project,
        model: &ProjectModel,
        module: Option<&str>,
        scope: Classpath,
        budget: &Budget,
    ) -> Result<Arc<Resolution>> {
        let repo = crate::maven_repository()
            .context("Local Maven repository unavailable. Configure RIVO_MAVEN_REPO")?;
        let mut cache = self
            .cached
            .try_lock_for(budget.remaining())
            .context("Maven classpath busy")?;
        cache
            .maven
            .get(project, model, &repo, module, scope, budget)
    }
}

pub(super) fn discover(
    roots: &mut Roots,
    project: &Project,
    model: &ProjectModel,
    repo: &Project,
    cache: &mut Cache,
    budget: &Budget,
) -> Result<()> {
    let graph = cache.get(project, model, repo, None, Classpath::Test, budget)?;
    if let Some(paths) = cache
        .0
        .front()
        .filter(|hit| Arc::ptr_eq(&hit.graph, &graph))
        .and_then(|hit| hit.archives.as_deref())
    {
        for (path, kind) in paths {
            budget.check()?;
            roots.add(repo, path, kind.clone())?;
        }
        return Ok(());
    }
    let mut paths = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut bytes = 0usize;
    for tests in [false, true] {
        for artifact in &graph.artifacts {
            budget.check()?;
            if (artifact.scope == "test") != tests {
                continue;
            }
            for source in [true, false] {
                if let Some(path) = artifact.archive(source)
                    && seen.insert(path.clone())
                {
                    let kind = if tests { Kind::Test } else { Kind::Standard };
                    roots.add(repo, &path, kind.clone())?;
                    bytes += path.as_os_str().len();
                    if bytes <= 4 << 20 {
                        paths.push((path, kind));
                    }
                }
            }
        }
    }
    if bytes <= 4 << 20
        && let Some(hit) = cache
            .0
            .front_mut()
            .filter(|hit| Arc::ptr_eq(&hit.graph, &graph))
    {
        // Cache candidate paths including absent source archives. Each
        // request checks current metadata before reusing an index.
        hit.archives = Some(paths);
    }
    Ok(())
}
