//! Cache models by immutable snapshot identity, preserving cancellation and
//! allowing unused workspace revisions to be reclaimed.
use anyhow::Result;
use parking_lot::Mutex;
use rivo_core::Budget;
use rivo_java::Snapshot;
use std::{
    sync::{Arc, Weak},
    time::Duration,
};

#[derive(Default)]
pub struct RevisionCache<T>(Mutex<Option<(Weak<Snapshot>, Arc<T>)>>);
impl<T> RevisionCache<T> {
    pub(crate) fn get_or_build(
        &self,
        db: &Arc<Snapshot>,
        budget: &Budget,
        build: impl FnOnce(&Snapshot, &Budget) -> Result<T>,
    ) -> Result<Arc<T>> {
        let key = Arc::downgrade(db);
        let mut cached = loop {
            budget.check()?;
            if let Some(slot) = self.0.try_lock_for(Duration::from_millis(25)) {
                break slot;
            }
        };
        if let Some((previous, data)) = cached.as_ref()
            && key.ptr_eq(previous)
        {
            return Ok(data.clone());
        }
        let data = Arc::new(build(db, budget)?);
        *cached = Some((key, data.clone()));
        Ok(data)
    }
    pub fn release(&self) {
        if let Some(mut cache) = self.0.try_lock() {
            *cache = None;
        }
    }
}
