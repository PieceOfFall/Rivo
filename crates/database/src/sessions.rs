//! The id for cancelling a query is distinct from both the server's process
//! number and the opaque result id. History never crosses a workspace.
use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use rivo_core::{Budget, CancellationToken};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

const HISTORY_LIMIT: usize = 100;

struct Session {
    id: u64,
    connection: String,
    query: String,
    since: Instant,
    elapsed: Option<Duration>,
    state: &'static str,
    status: &'static str,
    cancel: CancellationToken,
}

#[derive(Clone, Default)]
pub(super) struct Sessions(Arc<Mutex<VecDeque<Session>>>, Arc<AtomicU64>);

pub(super) struct Active {
    id: u64,
    sessions: Sessions,
    pub budget: Budget,
}

impl Sessions {
    pub fn begin(&self, connection: String, text: &str, request: &Budget) -> Result<Active> {
        request.check()?;
        let mut history = self.0.lock();
        if history.len() >= HISTORY_LIMIT {
            let pos = history
                .iter()
                .rposition(|s| s.elapsed.is_some())
                .context("Too many pending queries")?;
            history.remove(pos);
        }
        let id = self.1.fetch_add(1, Ordering::Relaxed) + 1;
        let cancel = request.cancel.child_token();
        let budget = Budget::new(cancel.clone(), request.remaining());
        history.push_front(Session {
            id,
            connection,
            query: text.chars().take(16_384).collect(),
            since: Instant::now(),
            elapsed: None,
            state: "SUBMITTED",
            status: "UNKNOWN",
            cancel,
        });
        Ok(Active {
            id,
            sessions: self.clone(),
            budget,
        })
    }

    pub fn cancel(&self, id: u64) -> Result<()> {
        let mut history = self.0.lock();
        let item = history
            .iter_mut()
            .find(|s| s.id == id)
            .context("Couldn't find database session")?;
        ensure!(item.elapsed.is_none(), "Query has already finished");
        item.state = "CANCELLING";
        item.cancel.cancel();
        Ok(())
    }

    pub fn recent(&self, connection: &str) -> Value {
        let history = self.0.lock();
        let queries=history.iter().filter(|s|s.connection==connection).map(|s|{
            json!({"sessionId":s.id,"timeSpentMs":s.elapsed.unwrap_or_else(||s.since.elapsed()).as_millis() as u64,"state":s.state,"status":s.status,"queryText":s.query})
        }).collect::<Vec<_>>();
        json!({"queries":queries})
    }
    pub fn expire(&self, idle: Duration) {
        self.0.lock().retain(|s| {
            s.elapsed
                .is_none_or(|d| s.since.elapsed().saturating_sub(d) < idle)
        });
    }
}
impl Active {
    pub fn running(&self) {
        if let Some(s) = self.sessions.0.lock().iter_mut().find(|s| s.id == self.id)
            && s.state == "SUBMITTED"
        {
            s.state = "RUNNING";
        }
    }
    pub fn finish(&self, status: &'static str) {
        if let Some(s) = self.sessions.0.lock().iter_mut().find(|s| s.id == self.id)
            && s.elapsed.is_none()
        {
            s.elapsed = Some(s.since.elapsed());
            s.state = "FINISHED";
            s.status = status;
        }
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        self.budget.cancel.cancel();
        self.finish("CANCELLED");
    }
}
