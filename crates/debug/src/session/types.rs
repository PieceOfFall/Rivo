use crate::breakpoints::model::Site;
use rivo_core::Budget;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::oneshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Phase {
    Running,
    Paused,
    Stopped,
}

#[derive(Clone)]
pub(crate) struct State {
    pub phase: Phase,
    pub position: Option<Value>,
    pub muted: bool,
    pub exit: Option<i32>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            phase: Phase::Running,
            position: None,
            muted: false,
            exit: None,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Action {
    StepInto,
    StepOver,
    StepOut,
    Resume,
    Pause,
    Stop,
    WaitForPause,
    DrainEvents,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Control {
    pub action: Action,
    pub timeout: Option<u64>,
    pub events_limit: Option<usize>,
    pub clear_events_after_read: Option<bool>,
}

pub enum Inspect {
    Memory(crate::MemoryQuery),
    Threads {
        enhanced: bool,
        offset: usize,
        limit: usize,
    },
    Stack {
        enhanced: bool,
        thread: Option<String>,
        offset: u32,
        limit: u32,
    },
    Frame {
        index: i64,
        depth: u32,
    },
    Read {
        index: i64,
        path: Vec<String>,
        enhanced: bool,
        depth: u32,
    },
    Eval {
        index: i64,
        expression: String,
        depth: u32,
    },
    Write {
        index: i64,
        path: Vec<String>,
        enhanced: bool,
        value: String,
    },
}

pub(crate) enum Command {
    Control(Action),
    Until(Site),
    Mute(bool),
    Inspect(Inspect),
    Capture { sequence: usize, extended: bool },
}

pub(crate) struct Request {
    pub command: Command,
    pub budget: Budget,
    pub response: oneshot::Sender<anyhow::Result<Value>>,
}
