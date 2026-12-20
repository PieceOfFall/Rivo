//! Runtime class archives are independent of the project's write scope. A
//! changed JDK invalidates method keys, locations and parent links together.
use super::{disk, graph::Graph};
use crate::roots::{Root, Roots};
use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use rivo_core::{Budget, Project};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) struct Data {
    pub graph: Graph,
    pub attached: super::attached::Cache,
    pub roots: Vec<Root>,
}

#[derive(Default)]
pub(crate) struct Cache(Mutex<Option<(Instant, Arc<Data>)>>);

fn archives(budget: &Budget) -> Result<Vec<Root>> {
    let home = rivo_toolchain::jdk::java_home().context("Missing SDK for call hierarchy")?;
    let sdk = Project::open(home)?;
    let mut roots = Roots::default();
    if sdk.root().join("lib/modules").is_file() || sdk.root().join("jmods/java.base.jmod").is_file()
    {
        roots.modules(&sdk, budget)?;
    } else {
        roots.legacy_runtime(&sdk, budget, true)?;
    }
    let roots = roots.into_items();
    ensure!(roots.len() <= 256, "Too many SDK runtime archives");
    Ok(roots)
}

impl Cache {
    pub(super) fn load(
        &self,
        sources: Option<&super::Catalog>,
        budget: &Budget,
    ) -> Result<(Arc<Data>, Option<super::attached::Scan>)> {
        let roots = archives(budget)?;
        let mut slot = loop {
            budget.check()?;
            if let Some(slot) = self.0.try_lock_for(Duration::from_millis(25)) {
                break slot;
            }
        };
        if let Some((used, data)) = &mut *slot
            && data.roots.len() == roots.len()
            && data
                .roots
                .iter()
                .zip(&roots)
                .all(|(a, b)| a.path == b.path && a.stamp == b.stamp)
        {
            *used = Instant::now();
            return Ok((data.clone(), None));
        }
        let (graph, guards) = disk::load(&roots, sources, budget)?;
        for root in &roots {
            budget.check()?;
            ensure!(
                root.stamp == root.owner.stamp(&root.path, crate::roots::MAX_ARCHIVE)?,
                "SDK changed during indexing. Retry the request"
            );
        }
        let data = Arc::new(Data {
            graph,
            roots,
            attached: Default::default(),
        });
        *slot = Some((Instant::now(), data.clone()));
        Ok((data, guards))
    }
    pub(crate) fn release_if_idle(&self, duration: Duration) {
        if let Some(mut slot) = self.0.try_lock()
            && slot
                .as_ref()
                .is_some_and(|(used, _)| used.elapsed() >= duration)
        {
            *slot = None;
        }
    }
}
