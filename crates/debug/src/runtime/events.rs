use crate::breakpoints::model::{Entry, Site};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::{collections::VecDeque, path::Path};

pub(crate) struct Events {
    session_id: String,
    pub dumps: crate::dumps::Files,
    errors: Mutex<VecDeque<Value>>,
    outputs: Mutex<VecDeque<Value>>,
}

fn push(queue: &Mutex<VecDeque<Value>>, event: Value) {
    let mut q = queue.lock();
    if q.len() >= 512 {
        q.pop_front();
    }
    q.push_back(event);
}
fn drain(queue: &Mutex<VecDeque<Value>>, limit: usize) -> Value {
    let mut q = queue.lock();
    let start = q.len().saturating_sub(limit.min(512));
    Value::Array(q.drain(start..).collect())
}
impl Events {
    pub fn new(session_id: &str, dumps: crate::dumps::Files) -> Self {
        Self {
            dumps,
            session_id: session_id.into(),
            errors: Default::default(),
            outputs: Default::default(),
        }
    }
    fn event(&self, kind: &str, id: &str, message: &str) -> Value {
        let now = jiff::Timestamp::now();
        let message = message.chars().take(8192).collect::<String>();
        let mut event = json!({"type":kind,"timestampMs":now.as_millisecond(),"timestampIso":format!("{now:.3}"),"sessionId":self.session_id,"message":message});
        if !id.is_empty() {
            event["breakpointId"] = json!(id);
        }
        event
    }
    pub fn error(&self, id: &str, message: &str) {
        push(&self.errors, self.event("BREAKPOINT_ERROR", id, message));
    }
    pub fn at(&self, entry: &Entry, kind: &str, message: &str, dump: Option<(&Path, usize)>) {
        let mut event = self.event(kind, &entry.id, message);
        if let Site::Line { uri, line, .. } = &entry.site {
            event["filePath"] = json!(uri);
            event["line"] = json!(line);
        }
        if let Some((path, bytes)) = dump {
            event["dumpPath"] = json!(path);
            event["byteCount"] = json!(bytes);
        }
        if kind == "BREAKPOINT_ERROR" {
            event["details"] = event["message"].clone();
            push(&self.errors, event);
        } else {
            push(&self.outputs, event);
        }
    }
    pub fn append(&self, target: &mut Value, drain_output: bool, limit: usize) {
        target["breakpointErrorsTail"] = drain(&self.errors, limit);
        if drain_output {
            target["tracepointOutputsTail"] = drain(&self.outputs, limit);
        }
    }
}
