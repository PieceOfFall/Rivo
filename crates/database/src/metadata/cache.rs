//! Namespace cache keys include the connection revision. Editing the target
//! must never reuse another server's metadata.
use super::{Connection, Namespace, Schema};
use parking_lot::Mutex;
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(15 * 60);
const MAX_BYTES: usize = 48 * 1024 * 1024;

struct Entry {
    connection: String,
    revision: String,
    namespace: Namespace,
    schema: Arc<Schema>,
    created: Instant,
}

#[derive(Default)]
pub(crate) struct Metadata(Mutex<VecDeque<Entry>>);
impl Metadata {
    pub fn get(&self, c: &Connection, ns: &Namespace) -> Option<Arc<Schema>> {
        self.0
            .lock()
            .iter()
            .find(|e| {
                e.connection == c.id
                    && e.revision == c.revision
                    && e.namespace == *ns
                    && e.created.elapsed() < TTL
            })
            .map(|e| e.schema.clone())
    }
    pub fn save(&self, c: &Connection, ns: Namespace, schema: Schema) {
        let mut items = self.0.lock();
        items.retain(|r| r.connection != c.id || (r.revision == c.revision && r.namespace != ns));
        items.push_front(Entry {
            connection: c.id.clone(),
            revision: c.revision.clone(),
            namespace: ns,
            schema: Arc::new(schema),
            created: Instant::now(),
        });
        let mut size = items.iter().map(|r| r.schema.size).sum::<usize>();
        while size > MAX_BYTES || items.len() > 128 {
            let Some(old) = items.pop_back() else { break };
            size = size.saturating_sub(old.schema.size);
        }
    }
    pub fn invalidate(&self, id: &str) {
        self.0.lock().retain(|r| r.connection != id);
    }
    pub fn expire(&self) {
        self.0.lock().retain(|r| r.created.elapsed() < TTL);
    }
}
