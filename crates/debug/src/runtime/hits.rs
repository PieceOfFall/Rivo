use super::Worker;
use crate::breakpoints::model::{Entry, Site, Suspend};
use anyhow::{Context, Result, ensure};
use rivo_jdwp::{Batch, Event, Kind, Location, Policy, Value};
use std::fmt::Write;

impl Worker {
    pub(super) fn handle(&mut self, batch: Batch) -> Result<()> {
        let mut hit = None;
        let mut event_thread = 0;
        for event in batch.events {
            if event.thread != 0 {
                event_thread = event.thread;
            }
            match event.kind {
                Kind::ClassPrepare => {
                    if let Some(class) = event.prepared {
                        self.traps.bind(&mut self.vm, &class, &self.events);
                    }
                }
                Kind::Step => {
                    if let Some(location) = event.location {
                        hit = Some((event.thread, location));
                    }
                }
                Kind::Breakpoint | Kind::MethodEntry | Kind::MethodExit | Kind::Exception => {
                    let Some(entry) = self.traps.entry(event.request) else {
                        continue;
                    };
                    let stop = match self.matches(&entry, &event) {
                        Ok(b) => b,
                        Err(e) => {
                            self.events
                                .at(&entry, "BREAKPOINT_ERROR", &e.to_string(), None);
                            entry.options.suspend_policy != Suspend::None
                        }
                    };
                    if stop && let Some(loc) = event.location {
                        hit = Some((event.thread, loc));
                        if entry.options.temporary {
                            self.bp.remove_temporary(&entry)?;
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some((thread, location)) = hit
            && batch.policy != Policy::None
        {
            if self.selected.is_none() {
                return self.paused(thread, location, batch.policy);
            }
            if self.pending.len() < 64 {
                self.pending.push_back((thread, location, batch.policy));
                return Ok(());
            }
            self.events.error("", "Too many concurrent paused threads");
        }
        match batch.policy {
            Policy::All => self.vm.wire.resume()?,
            Policy::Thread if event_thread != 0 => self.vm.wire.resume_thread(event_thread)?,
            _ => {}
        }
        Ok(())
    }

    fn matches(&mut self, entry: &Entry, event: &Event) -> Result<bool> {
        let loc = event.location.context("Missing JVM breakpoint location")?;
        if let Site::Method { method, .. } = &entry.site {
            let actual = self.vm.method(loc)?.name;
            let matched = if let Some(suffix) = method.strip_prefix('*') {
                actual.ends_with(suffix)
            } else if let Some(prefix) = method.strip_suffix('*') {
                actual.starts_with(prefix)
            } else {
                &actual == method
            };
            if !matched {
                return Ok(false);
            }
        }
        let options = &entry.options;
        if let Some(condition) = &options.condition {
            let value = self
                .vm
                .evaluate_value(event.thread, 0, condition, false)
                .map_err(|err| {
                    anyhow::anyhow!(
                        "Failed to evaluate breakpoint condition\n'{condition}'\nReason: {err}"
                    )
                })?;
            ensure!(
                matches!(value, Value::Bool(_)),
                "Breakpoint condition must evaluate to boolean"
            );
            if value == Value::Bool(false) {
                return Ok(false);
            }
        }
        let mut message = String::new();
        if options.is_log_message {
            writeln!(
                message,
                "Breakpoint reached at {}",
                self.vm.describe_location(loc)?
            )?;
        }
        if let Some(expression) = &options.log_expression {
            let value = self.vm.evaluate_value(event.thread, 0, expression, false)?;
            writeln!(message, "{}", self.vm.display(value)?)?;
        }
        if options.is_log_stack {
            for frame in self
                .vm
                .wire
                .frames(event.thread, 0, -1)?
                .into_iter()
                .take(100)
            {
                writeln!(
                    message,
                    "\tat {}",
                    self.vm.describe_location(frame.location)?
                )?;
            }
        }
        if !message.is_empty() {
            self.events.at(entry, "TRACEPOINT_OUTPUT", &message, None);
        }
        if options.is_capture_thread_dump {
            match self.vm.dump(&self.events, true) {
                Ok(dump) => self.events.at(
                    entry,
                    "TRACEPOINT_OUTPUT",
                    "Thread dump captured.",
                    Some((&dump.path, dump.bytes)),
                ),
                Err(e) => self
                    .events
                    .at(entry, "THREAD_DUMP_FAILURE", &e.to_string(), None),
            }
        }
        if options.temporary && options.suspend_policy == Suspend::None {
            self.bp.remove_temporary(entry)?;
        }
        Ok(options.suspend_policy != Suspend::None)
    }
}

impl crate::vm::Vm {
    pub(crate) fn describe_location(&mut self, loc: Location) -> Result<String> {
        let class = self.class_name(loc.class)?;
        let method = self.method(loc)?.name;
        let file = match self.wire.source_file(loc.class) {
            Ok(file) => file,
            Err(e) if crate::vm::no_metadata(&e) => "Unknown Source".to_owned(),
            Err(e) => return Err(e),
        };
        let at = if loc.offset == u64::MAX {
            "Native Method".to_owned()
        } else if let Some(line) = self.line(loc)? {
            format!("{file}:{line}")
        } else {
            file
        };
        Ok(format!("{class}.{method}({at})"))
    }
}
