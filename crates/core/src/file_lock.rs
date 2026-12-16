//! Process-wide advisory locks for exclusive project operations.
use std::{
    fs::{File, TryLockError},
    path::Path,
};

/// The guard owns the exclusive lock and the file it was acquired on.
#[must_use = "keep the guard alive for the entire operation"]
pub struct ExclusiveLock(File);

impl ExclusiveLock {
    /// Takes ownership of a freshly opened, unlocked file.
    pub fn try_acquire(file: File) -> Result<Self, TryLockError> {
        file.try_lock()?;
        Ok(Self(file))
    }

    /// Open a stable lock path without truncating the existing file.
    pub fn try_open(path: impl AsRef<Path>) -> Result<Self, TryLockError> {
        let file = File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(path)
            .map_err(TryLockError::Error)?;
        Self::try_acquire(file)
    }

    /// Only genuine contention should be reported as a busy project.
    pub fn open_or_busy(path: impl AsRef<Path>, busy: &'static str) -> anyhow::Result<Self> {
        match Self::try_open(path) {
            Ok(lock) => Ok(lock),
            Err(TryLockError::WouldBlock) => anyhow::bail!(busy),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
}

impl Drop for ExclusiveLock {
    fn drop(&mut self) {
        // Unix locks follow the open file description. A parallel fork
        // can keep a duplicate alive until exec, even with CLOEXEC. End
        // ownership explicitly. Closing the file remains the fallback.
        let _ = self.0.unlock();
    }
}
