//! The public handle never borrows the wire. Requests are serialized on one
//! owning worker. A waiter can be interrupted by another client pausing or
//! stopping the process because waiting uses state notifications only.
mod output;
pub(crate) mod types;
use crate::{
    breakpoints::{model::Site, source},
    runtime::Events,
};
use anyhow::{Context, Result, bail, ensure};
use rivo_core::{Budget, Project};
use serde_json::{Value, json};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};
use tokio::sync::{oneshot, watch};
pub use types::{Action, Control, Inspect};
use types::{Command, Phase, Request, State};

pub struct Session {
    pub id: String,
    pub name: String,
    pub(crate) config: Option<String>,
    pub(crate) process: Option<rivo_process::Session>,
    pub(crate) state: watch::Receiver<State>,
    pub(crate) sender: mpsc::SyncSender<Request>,
    pub(crate) events: Arc<Events>,
}

impl Session {
    pub fn active(&self) -> bool {
        self.state.borrow().phase != Phase::Stopped
    }
    pub fn status(&self) -> Value {
        let state = self.state.borrow().clone();
        let mut out = json!({"sessionId":self.id,"name":self.name,"state":state.phase});
        if state.phase == Phase::Stopped {
            if let Some(code) = state.exit {
                out["exitCode"] = json!(code);
            }
        } else {
            if let Some(name) = &self.config {
                out["runConfigurationName"] = json!(name);
            }
            if let Some(position) = state.position {
                out["currentPosition"] = position;
            }
            if state.muted {
                out["breakpointsMuted"] = json!(true);
            }
        }
        out
    }
    pub(crate) async fn start_result(&self, grace: Duration, budget: &Budget) -> Result<Value> {
        self.wait(grace, budget).await?;
        let mut status = self.status();
        status.as_object_mut().unwrap().remove("currentPosition");
        if let Some(run) = &self.process {
            status["output"] = json!(run.preview(16384).await?);
            status["fullOutputPath"] = json!(run.path);
        }
        Ok(status)
    }
    async fn wait(&self, limit: Duration, budget: &Budget) -> Result<bool> {
        if self.state.borrow().phase != Phase::Running {
            return Ok(true);
        }
        if limit.is_zero() {
            return Ok(false);
        }
        let mut rx = self.state.clone();
        tokio::select! {
            result=rx.wait_for(|s|s.phase!=Phase::Running)=>{result.context("Debug session closed")?; Ok(true)}
            _=tokio::time::sleep(limit.min(budget.remaining()))=>Ok(false),
            _=budget.cancel.cancelled()=>bail!("Request cancelled")
        }
    }

    async fn execute(&self, command: Command, budget: &Budget) -> Result<Value> {
        budget.check()?;
        let (tx, rx) = oneshot::channel();
        self.sender
            .try_send(Request {
                command,
                budget: budget.clone(),
                response: tx,
            })
            .map_err(|err| match err {
                mpsc::TrySendError::Full(_) => {
                    anyhow::anyhow!("Too many pending debugger requests")
                }
                mpsc::TrySendError::Disconnected(_) => anyhow::anyhow!("Debug session has stopped"),
            })?;
        tokio::select! {
            result=rx=>result.context("Debugger closed before replying")?,
            _=tokio::time::sleep(budget.remaining())=>bail!("Debugger request timed out"),
            _=budget.cancel.cancelled()=>bail!("Request cancelled"),
        }
    }
    pub async fn inspect(&self, what: Inspect, budget: &Budget) -> Result<Value> {
        if !matches!(what, Inspect::Threads { .. }) {
            ensure!(
                self.state.borrow().phase == Phase::Paused,
                "Session '{}' is not suspended. Use control_session(action=WAIT_FOR_PAUSE) to wait for a breakpoint hit, or control_session(action=PAUSE) to suspend execution first.",
                self.name
            );
        }
        self.execute(Command::Inspect(what), budget).await
    }
    pub async fn mute(&self, muted: bool, budget: &Budget) -> Result<Value> {
        self.execute(Command::Mute(muted), budget).await?;
        Ok(json!({"sessionId":self.id,"breakpointsMuted":muted}))
    }

    pub async fn control(&self, call: Control, budget: &Budget) -> Result<Value> {
        let action = call.action;
        let limit = call.events_limit.unwrap_or(100);
        ensure!(
            (1..=1000).contains(&limit),
            "eventsLimit must be in 1..=1000"
        );
        let timeout = call.timeout.unwrap_or(if action == Action::WaitForPause {
            30_000
        } else {
            10_000
        });
        ensure!(
            timeout > 0 || action == Action::Resume,
            "Only RESUME allows a zero timeout"
        );
        let before = self.state.borrow().phase;
        if before != Phase::Stopped {
            if !matches!(action, Action::WaitForPause | Action::DrainEvents) {
                self.execute(Command::Control(action), budget).await?;
            }
            if !matches!(action, Action::DrainEvents | Action::Pause) {
                self.wait(Duration::from_millis(timeout), budget).await?;
            }
        }
        let state = self.state.borrow().clone();
        let phase = if before != Phase::Stopped && action == Action::Resume && timeout == 0 {
            Phase::Running
        } else {
            state.phase
        };
        let mut out = json!({"status":phase,"sessionId":self.id});
        if before == Phase::Stopped {
            out["message"] = json!("The session is already stopped.");
            if let Some(code) = state.exit {
                out["exitCode"] = code.into();
            }
        }
        if state.muted {
            out["breakpointsMuted"] = true.into();
        }
        if phase == Phase::Paused {
            if let Some(position) = state.position {
                out["newPosition"] = position;
            }
            if let Ok(values) = self
                .inspect(Inspect::Frame { index: 0, depth: 0 }, budget)
                .await
            {
                out["frameValues"] = values;
            }
            if before == Phase::Paused && matches!(action, Action::WaitForPause | Action::Pause) {
                out["message"] = json!(format!("Session '{}' is already paused.", self.name));
            }
        }
        // The reference accepts clearEventsAfterRead but always removes any
        // events it has returned, including after the process has stopped.
        self.events
            .append(&mut out, action == Action::DrainEvents, limit);
        Ok(out)
    }

    pub async fn run_to(
        &self,
        p: &Project,
        path: &str,
        line: u32,
        timeout: Duration,
        budget: &Budget,
    ) -> Result<Value> {
        let (site, _) = source::line_site(p, path, line, budget)?;
        self.run_to_site(site, timeout, budget).await
    }
    async fn run_to_site(&self, site: Site, timeout: Duration, budget: &Budget) -> Result<Value> {
        self.execute(Command::Until(site), budget).await?;
        let complete = self.wait(timeout, budget).await?;
        let state = self.state.borrow();
        let outcome = if complete {
            json!(state.phase)
        } else {
            json!("timeout")
        };
        let mut out = json!({"sessionId":self.id,"outcome":outcome});
        if let Some(position) = &state.position {
            out["currentPosition"] = position.clone();
        }
        Ok(out)
    }
}

impl Session {
    pub async fn dumps(
        &self,
        count: usize,
        interval_ms: u64,
        extended: bool,
        budget: &Budget,
    ) -> Result<Value> {
        ensure!((1..=10).contains(&count), "count must be between 1 and 10.");
        ensure!(
            interval_ms.saturating_mul(count as u64) <= 300000,
            "Dump schedule exceeds five minutes"
        );
        let mut results = Vec::new();
        let mut failures = Vec::new();
        let start = tokio::time::Instant::now();
        for i in 0..count {
            if i != 0 {
                tokio::select! {
                    _=tokio::time::sleep_until(start+Duration::from_millis(interval_ms*i as u64))=>{},
                    _=tokio::time::sleep(budget.remaining())=>break,
                    _=budget.cancel.cancelled()=>bail!("Request cancelled"),
                }
            }
            match self
                .execute(
                    Command::Capture {
                        sequence: i + 1,
                        extended,
                    },
                    budget,
                )
                .await
            {
                Ok(result) => results.push(result),
                Err(err) => failures.push(json!({"sequenceNumber":i+1,"message":err.to_string()})),
            }
        }
        ensure!(!results.is_empty(), "Thread dump failed. {failures:?}");
        Ok(
            json!({"sessionId":self.id,"intervalMilliseconds":interval_ms,"includedExtended":extended,"dumps":results,"failures":failures}),
        )
    }
}
