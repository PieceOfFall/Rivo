//! Project-isolated database connections, query sessions and data interchange.
mod catalog;
mod diagnostic;
mod exchange;
pub use exchange::import::Import;
pub use rivo_data::input::Source as ImportFile;
pub use rivo_data::output::{Export, list as extractors};
mod metadata;
pub use metadata::{Inspect, Scope};
mod queries;
mod results;
mod sessions;
pub use catalog::{Catalog, Connection};
pub use queries::Query;
pub use rivo_db_core::Dbms;

use rivo_core::Project;

pub struct Database {
    pub catalog: Catalog,
    project: Project,
    metadata: metadata::Metadata,
    results: results::Results,
    sessions: sessions::Sessions,
    permits: std::sync::Arc<tokio::sync::Semaphore>,
}

impl Database {
    pub fn release_idle(&self, idle: std::time::Duration) {
        self.metadata.expire();
        self.results.expire();
        self.sessions.expire(idle);
    }
    pub fn new(project: Project) -> Self {
        Self {
            catalog: Catalog::new(project.clone()),
            project,
            metadata: Default::default(),
            results: Default::default(),
            sessions: Default::default(),
            permits: tokio::sync::Semaphore::new(4).into(),
        }
    }
}
