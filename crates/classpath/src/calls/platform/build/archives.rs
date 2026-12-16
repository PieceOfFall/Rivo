//! Overlap decompression with class indexing. One reader owns all archive
//! handles. The consumer alone assigns IDs, preserving the original order.
#[cfg(test)]
mod tests;
use crate::{
    archive,
    roots::{Kind, Root},
};
use anyhow::{Result, anyhow, ensure};
use rivo_core::Budget;
use std::{
    sync::mpsc::{SyncSender, sync_channel},
    thread,
};

const BATCH: usize = 32;
const BYTES: usize = 256 << 10;

struct Entry {
    root: u16,
    module: Option<String>,
    path: String,
    data: Vec<u8>,
}

fn read(roots: &[Root], budget: &Budget, tx: SyncSender<Vec<Entry>>) -> Result<()> {
    let mut batch = Vec::with_capacity(BATCH);
    let mut size = 0;
    let mut expanded = 0;
    for (id, root) in roots.iter().enumerate() {
        budget.check()?;
        let id = u16::try_from(id)?;
        let mut jar = archive::load(root, budget)?;
        for i in 0..jar.len() {
            if i % 64 == 0 {
                budget.check()?;
            }
            let name = jar.name(i)?;
            let Some(path) = name.strip_suffix(".class") else {
                continue;
            };
            let (module, path) = if matches!(root.kind, Kind::Image) {
                let Some((module, name)) = path.split_once('/') else {
                    continue;
                };
                (Some(module.to_owned()), name)
            } else {
                (None, path.strip_prefix("classes/").unwrap_or(path))
            };
            if path.starts_with("META-INF/")
                || path.ends_with("module-info")
                || path.ends_with("package-info")
            {
                continue;
            }
            let data = archive::read(&mut jar, &name, budget)?;
            expanded += data.len();
            ensure!(
                expanded <= 512 << 20,
                "Expanded SDK bytecode exceeds 512 MiB"
            );
            size += data.len();
            batch.push(Entry {
                root: id,
                module,
                path: path.to_owned(),
                data,
            });
            if batch.len() == BATCH || size >= BYTES {
                if tx.send(batch).is_err() {
                    // The consumer returned its own parse or budget error.
                    return Ok(());
                }
                batch = Vec::with_capacity(BATCH);
                size = 0;
            }
        }
    }
    if !batch.is_empty() {
        tx.send(batch)
            .map_err(|_| anyhow!("SDK index reader stopped"))?;
    }
    Ok(())
}

pub(super) fn visit(
    roots: &[Root],
    budget: &Budget,
    mut add: impl FnMut(u16, Option<&str>, &str, &[u8]) -> Result<()>,
) -> Result<()> {
    budget.check()?;
    thread::scope(|scope| {
        // A rendezvous channel holds no additional queued batches.
        let (tx, rx) = sync_channel(0);
        let worker = thread::Builder::new()
            .name("rivo-sdk-reader".into())
            .spawn_scoped(scope, move || read(roots, budget, tx))?;
        // Consume by value so any failure disconnects the reader before join.
        let indexed = rx.into_iter().flatten().try_for_each(|entry| {
            budget.check()?;
            add(
                entry.root,
                entry.module.as_deref(),
                &entry.path,
                &entry.data,
            )
        });
        let finished = worker
            .join()
            .map_err(|_| anyhow!("SDK reader thread failed"))?;
        indexed.and(finished)
    })
}
