//! One blocking worker owns a connection. All frame reads, event handling,
//! and requests for this JVM are serialized, including breakpoint rebinding.
mod events;
mod hits;
mod traps;
use crate::{
    Action, Breakpoints, Inspect,
    breakpoints::model::{Entry, Owner},
    session::types::{Command, Phase, Request, State},
    vm::{Sources, Vm},
};
use anyhow::{Context, Result, bail};
pub(crate) use events::Events;
use rivo_jdwp::{Connection, Kind, Location, Policy, Step};
use serde_json::{Value, json};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};
use tokio::sync::watch;
use traps::Traps;

struct Worker {
    vm: Vm,
    bp: Breakpoints,
    traps: Traps,
    events: Arc<Events>,
    state: watch::Sender<State>,
    selected: Option<u64>,
    suspended: Policy,
    pending: std::collections::VecDeque<(u64, Location, Policy)>,
    process: Option<rivo_process::Session>,
    stopping: bool,
    memory: crate::memory::Memory,
}

pub(crate) fn drive(
    wire: Connection,
    sources: Sources,
    process: Option<rivo_process::Session>,
    bp: Breakpoints,
    events: Arc<Events>,
    state: watch::Sender<State>,
    rx: mpsc::Receiver<Request>,
) -> Result<()> {
    let mut worker = Worker {
        vm: Vm::new(wire, sources),
        bp,
        traps: Traps::default(),
        events,
        state,
        selected: None,
        suspended: Policy::None,
        pending: Default::default(),
        process,
        stopping: false,
        memory: Default::default(),
    };
    worker.run(rx)
}

impl Worker {
    fn run(&mut self, rx: mpsc::Receiver<Request>) -> Result<()> {
        self.sync()?;
        while !self.stopping {
            self.sync_if_changed()?;
            // Process a bounded burst before checking the mailbox. A hot
            // tracepoint cannot indefinitely postpone a STOP or PAUSE request.
            let mut idle = true;
            for _ in 0..16 {
                let Some(batch) = self.vm.wire.next_event(Duration::ZERO)? else {
                    break;
                };
                idle = false;
                if batch.events.iter().any(|e| e.kind == Kind::VmDeath) {
                    return Ok(());
                }
                self.handle(batch)?;
            }
            let interval = if !idle {
                0
            } else if self.selected.is_some() {
                100
            } else {
                10
            };
            match rx.recv_timeout(Duration::from_millis(interval)) {
                Ok(request) => {
                    if request.response.is_closed() {
                        continue;
                    }
                    let result = request
                        .budget
                        .check()
                        .and_then(|_| self.dispatch(request.command));
                    let _ = request.response.send(result);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.stop()?;
                }
            }
        }
        Ok(())
    }

    fn sync(&mut self) -> Result<()> {
        let muted = self.state.borrow().muted;
        self.traps.sync(&mut self.vm, &self.bp, muted, &self.events)
    }
    fn sync_if_changed(&mut self) -> Result<()> {
        if self.traps.needs_sync(&self.bp) {
            self.sync()?;
        }
        Ok(())
    }
    fn thread(&self) -> Result<u64> {
        self.selected.context("Session is not suspended.")
    }
    fn resume(&mut self) -> Result<()> {
        let thread = self.thread()?;
        // Edits are committed outside this worker. A resume can arrive while
        // the mailbox is waiting, after the last generation check. Arm the
        // updated traps while the VM is still stopped at the original line.
        self.sync_if_changed()?;
        match self.suspended {
            Policy::All => self.vm.wire.resume()?,
            Policy::Thread => self.vm.wire.resume_thread(thread)?,
            Policy::None => bail!("No suspended event"),
        }
        if let Some((other, loc, policy)) = self.pending.pop_front() {
            return self.paused(other, loc, policy);
        }
        self.selected = None;
        self.suspended = Policy::None;
        self.state.send_modify(|s| {
            s.phase = Phase::Running;
            s.position = None;
        });
        Ok(())
    }
    fn paused(&mut self, thread: u64, location: Location, policy: Policy) -> Result<()> {
        self.traps.on_pause(&mut self.vm)?;
        self.selected = Some(thread);
        self.suspended = policy;
        let position = self.vm.position(location).ok().flatten();
        self.state.send_modify(|s| {
            s.phase = Phase::Paused;
            s.position = position;
        });
        Ok(())
    }
    fn pause(&mut self) -> Result<()> {
        if self.selected.is_some() {
            return Ok(());
        }
        self.vm.wire.suspend()?;
        let result = self.find_thread();
        match result {
            Ok((thread, loc)) => self.paused(thread, loc, Policy::All),
            Err(err) => {
                self.vm.wire.resume()?;
                Err(err)
            }
        }
    }
    fn find_thread(&mut self) -> Result<(u64, Location)> {
        let mut fallback = None;
        for thread in self.vm.wire.threads()?.into_iter().take(512) {
            let Ok(frames) = self.vm.wire.frames(thread, 0, 1) else {
                continue;
            };
            if let Some(frame) = frames.first() {
                fallback.get_or_insert((thread, frame.location));
                if self.vm.wire.thread_name(thread).is_ok_and(|s| s == "main") {
                    return Ok((thread, frame.location));
                }
            }
        }
        fallback.context("No suspended thread has a stack frame")
    }
    fn stop(&mut self) -> Result<()> {
        self.stopping = true;
        self.state.send_modify(|s| {
            s.phase = Phase::Running;
            s.position = None;
        });
        if let Some(run) = &self.process {
            run.stop();
        } else {
            self.vm.wire.dispose()?;
        }
        Ok(())
    }

    fn dispatch(&mut self, command: Command) -> Result<Value> {
        match command {
            Command::Control(action) => match action {
                Action::Pause => self.pause()?,
                Action::Stop => self.stop()?,
                Action::Resume => self.resume()?,
                Action::StepInto | Action::StepOver | Action::StepOut => {
                    let thread = self.thread()?;
                    let depth = match action {
                        Action::StepInto => Step::Into,
                        Action::StepOver => Step::Over,
                        _ => Step::Out,
                    };
                    self.traps.step(&mut self.vm, thread, depth)?;
                    self.resume()?;
                }
                Action::WaitForPause | Action::DrainEvents => {}
            },
            Command::Until(site) => {
                self.thread()?;
                self.traps.until(Entry {
                    id: "run-to-line".into(),
                    site,
                    owner: Owner::Agent,
                    options: Default::default(),
                });
                self.resume()?;
            }
            Command::Mute(muted) => {
                self.state.send_modify(|s| s.muted = muted);
                self.sync()?;
            }
            Command::Capture { sequence, extended } => {
                return Ok(self.vm.dump(&self.events, extended)?.result(sequence));
            }
            Command::Inspect(inspect) => return self.inspect(inspect),
        }
        Ok(Value::Null)
    }

    fn frame_index(&mut self, thread: u64, index: i64) -> Result<u32> {
        match u32::try_from(index) {
            Ok(n) => Ok(n),
            Err(_) => {
                let count = self.vm.wire.frame_count(thread)?;
                bail!(
                    "Frame index {index} out of bounds. Available frames: 0-{}",
                    count.saturating_sub(1)
                );
            }
        }
    }

    fn inspect(&mut self, inspect: Inspect) -> Result<Value> {
        if let Inspect::Threads {
            offset,
            limit,
            enhanced,
        } = inspect
        {
            return self.vm.threads(self.selected, offset, limit, enhanced);
        }
        let current = self.thread()?;
        match inspect {
            Inspect::Stack {
                enhanced,
                thread,
                offset,
                limit,
            } => self.vm.stack(current, thread, offset, limit, enhanced),
            Inspect::Threads { .. } => unreachable!(),
            Inspect::Memory(query) => {
                let collect = query.collects();
                if collect {
                    self.traps.reset(&mut self.vm)?;
                }
                let result = self.memory.run(&mut self.vm, current, query);
                if collect {
                    self.sync()?;
                }
                result
            }
            Inspect::Frame { index, depth } => {
                let index = self.frame_index(current, index)?;
                Ok(json!(self.vm.frame_values(current, index, depth)?))
            }
            Inspect::Read {
                index,
                path,
                depth,
                enhanced,
            } => {
                let index = self.frame_index(current, index)?;
                Ok(json!(
                    self.vm.read_path(current, index, &path, depth, enhanced)?
                ))
            }
            Inspect::Eval {
                index,
                expression,
                depth,
            } => {
                let index = self.frame_index(current, index)?;
                if expression.trim().is_empty() {
                    return Ok(json!(format!("{expression} = undefined")));
                }
                let text = if expression.contains('(') || expression.contains("new") {
                    // A nested event while invoking would block the single JDWP
                    // reply reader. Temporarily remove requests, also on error.
                    self.traps.reset(&mut self.vm)?;
                    let value = self.vm.evaluate(current, index, &expression, depth);
                    self.sync()?;
                    value?
                } else {
                    self.vm.evaluate(current, index, &expression, depth)?
                };
                Ok(json!(text))
            }
            Inspect::Write {
                index,
                path,
                value,
                enhanced,
            } => {
                let index = self.frame_index(current, index)?;
                self.vm.assign(current, index, &path, &value, enhanced)
            }
        }
    }
}
