//! Project-scoped filesystem, edit and search primitives shared by all adapters.
mod file_lock;
pub use file_lock::ExclusiveLock;

mod platform;
pub use platform::canonical_path;

mod project;
pub use project::{FileStamp, MAX_FILE_BYTES, Project, slash};

use anyhow::{Result, ensure};
use std::time::{Duration, Instant};
pub use tokio_util::sync::CancellationToken;

/// One deadline propagates through traversal, parsing and tool dispatch.
#[derive(Clone, Debug)]
pub struct Budget {
    pub cancel: CancellationToken,
    deadline: Instant,
}

impl Budget {
    pub fn new(cancel: CancellationToken, duration: Duration) -> Self {
        let now = Instant::now();
        Self {
            cancel,
            deadline: now.checked_add(duration).unwrap_or(now),
        }
    }
    pub fn seconds(seconds: u64) -> Self {
        Self::new(CancellationToken::new(), Duration::from_secs(seconds))
    }
    pub fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
    /// A sub-operation may shorten the remaining time, never extend the
    /// caller's deadline. Cancellation works across both budgets.
    pub fn capped(&self, limit: Duration) -> Self {
        let end = Instant::now().checked_add(limit).unwrap_or(self.deadline);
        Self {
            cancel: self.cancel.clone(),
            deadline: self.deadline.min(end),
        }
    }
    pub fn check(&self) -> Result<()> {
        ensure!(!self.cancel.is_cancelled(), "Request cancelled");
        ensure!(Instant::now() < self.deadline, "Request timed out");
        Ok(())
    }
}

mod read;
pub use read::{Lines, Position, ReadOptions, byte_offset, normalized};

mod search;
pub use search::{InvalidPattern, Scope, Search, excluded_dir, java_name_bucket, search_result};

mod transaction;
pub use transaction::Change;

mod patch;
