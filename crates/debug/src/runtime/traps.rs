//! Map each breakpoint to concrete class-loader and bytecode locations.
//! Listen for future prepares before enumerating classes already loaded.
use super::Events;
use crate::{
    Breakpoints,
    breakpoints::model::{Entry, Site, Suspend},
    vm::{Vm, type_name},
};
use anyhow::{Result, ensure};
use rivo_jdwp::{Class, Kind, Location, Modifier, Policy, ProtocolError, Step};
use std::collections::{HashMap, HashSet};

struct Installed {
    kind: Kind,
    entry: Option<Entry>,
}
#[derive(Default)]
pub(super) struct Traps {
    registrations: HashMap<u32, Installed>,
    entries: Vec<Entry>,
    bound: HashSet<(u64, String)>,
    prepare: HashSet<String>,
    generation: Option<u64>,
    step: Option<u32>,
    until: Option<Entry>,
}

fn policy(entry: &Entry) -> Policy {
    // Conditional/log-only events need access to the event frame. Resume that
    // thread immediately after reading it when no suspension was requested.
    match entry.options.suspend_policy {
        Suspend::All => Policy::All,
        Suspend::Thread | Suspend::None => Policy::Thread,
    }
}

fn clear(vm: &mut Vm, kind: Kind, request: u32) -> Result<()> {
    if let Err(e) = vm.wire.clear_event(kind, request)
        && !e
            .downcast_ref::<ProtocolError>()
            .is_some_and(|e| e.code == 41)
    {
        return Err(e);
    }
    Ok(())
}
impl Traps {
    pub fn entry(&self, request: u32) -> Option<Entry> {
        self.registrations.get(&request)?.entry.clone()
    }
    pub fn needs_sync(&self, breakpoints: &Breakpoints) -> bool {
        self.generation != Some(breakpoints.generation())
    }

    pub fn reset(&mut self, vm: &mut Vm) -> Result<()> {
        for (id, trap) in self.registrations.drain() {
            clear(vm, trap.kind, id)?;
        }
        self.bound.clear();
        self.prepare.clear();
        self.generation = None;
        Ok(())
    }
    fn install(
        &mut self,
        vm: &mut Vm,
        entry: &Entry,
        kind: Kind,
        filter: Modifier<'_>,
    ) -> Result<()> {
        ensure!(
            self.registrations.len() < 16384,
            "Too many active JVM breakpoint requests"
        );
        let request = vm.wire.request_event(kind, policy(entry), &[filter])?;
        self.registrations.insert(
            request,
            Installed {
                kind,
                entry: Some(entry.clone()),
            },
        );
        Ok(())
    }
    fn watch(&mut self, vm: &mut Vm, pattern: &str) -> Result<()> {
        if self.prepare.insert(pattern.to_owned()) {
            let kind = Kind::ClassPrepare;
            let request =
                vm.wire
                    .request_event(kind, Policy::All, &[Modifier::ClassMatch(pattern)])?;
            self.registrations
                .insert(request, Installed { kind, entry: None });
        }
        Ok(())
    }

    pub fn sync(
        &mut self,
        vm: &mut Vm,
        store: &Breakpoints,
        muted: bool,
        events: &Events,
    ) -> Result<()> {
        self.reset(vm)?;
        let generation = store.generation();
        let mut entries = if muted { vec![] } else { store.active()? };
        if let Some(entry) = &self.until {
            entries.retain(|e| !entry.site.same(&e.site));
            entries.push(entry.clone());
        }
        for entry in &entries {
            if let Err(err) = self.prepare_entry(vm, entry) {
                events.error(&entry.id, &err.to_string());
            }
        }
        self.entries = entries;
        if !self.prepare.is_empty() {
            for class in vm
                .wire
                .classes()?
                .into_iter()
                .filter(|c| c.prepared() && c.signature.starts_with('L'))
            {
                self.bind(vm, &class, events);
            }
        }
        self.generation = Some(generation);
        Ok(())
    }

    fn prepare_entry(&mut self, vm: &mut Vm, entry: &Entry) -> Result<()> {
        match &entry.site {
            Site::Line { path, .. } => {
                for name in vm.sources.names(path)?.to_owned() {
                    self.watch(vm, &format!("{name}*"))?;
                }
            }
            Site::Method {
                class,
                entry: enter,
                exit,
                ..
            } => {
                if *enter {
                    self.install(vm, entry, Kind::MethodEntry, Modifier::ClassMatch(class))?;
                }
                if *exit {
                    self.install(vm, entry, Kind::MethodExit, Modifier::ClassMatch(class))?;
                }
            }
            Site::Exception {
                class: Some(name), ..
            } => self.watch(vm, name)?,
            Site::Exception {
                class: None,
                caught,
                uncaught,
            } => self.install(
                vm,
                entry,
                Kind::Exception,
                Modifier::Exception {
                    class: 0,
                    caught: *caught,
                    uncaught: *uncaught,
                },
            )?,
            Site::JavaScriptException => {}
        }
        Ok(())
    }

    pub fn bind(&mut self, vm: &mut Vm, class: &Class, events: &Events) {
        let name = type_name(&class.signature);
        for index in 0..self.entries.len() {
            let entry = &self.entries[index];
            let wanted = match &entry.site {
                Site::Line { path, .. } => vm.sources.names(path).is_ok_and(|names| {
                    names.iter().any(|n| {
                        name == *n || name.strip_prefix(n).is_some_and(|r| r.starts_with('$'))
                    })
                }),
                Site::Exception {
                    class: Some(target),
                    ..
                } => name == *target,
                _ => false,
            };
            if !wanted || !self.bound.insert((class.id, entry.id.clone())) {
                continue;
            }
            let entry = entry.clone();
            if let Err(err) = self.bind_entry(vm, class, &entry) {
                events.error(&entry.id, &err.to_string());
            }
        }
    }

    fn bind_entry(&mut self, vm: &mut Vm, class: &Class, entry: &Entry) -> Result<()> {
        match &entry.site {
            Site::Exception {
                caught, uncaught, ..
            } => self.install(
                vm,
                entry,
                Kind::Exception,
                Modifier::Exception {
                    class: class.id,
                    caught: *caught,
                    uncaught: *uncaught,
                },
            )?,
            Site::Line { line, .. } => {
                for method in vm
                    .methods(class.id)?
                    .iter()
                    .filter(|m| m.flags & (0x0100 | 0x0400) == 0)
                {
                    let table = vm.lines(class.id, method.id)?;
                    if let Some(row) = table.iter().find(|l| l.line == *line as i32) {
                        let loc = Location {
                            type_tag: class.type_tag,
                            class: class.id,
                            method: method.id,
                            offset: row.offset,
                        };
                        self.install(vm, entry, Kind::Breakpoint, Modifier::At(loc))?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub fn until(&mut self, entry: Entry) {
        self.until = Some(entry);
        self.generation = None;
    }
    pub fn step(&mut self, vm: &mut Vm, thread: u64, depth: Step) -> Result<()> {
        let request = vm.wire.request_event(
            Kind::Step,
            Policy::All,
            &[
                Modifier::Step { thread, depth },
                Modifier::ClassExclude("java.*"),
                Modifier::ClassExclude("sun.*"),
                Modifier::ClassExclude("jdk.*"),
                Modifier::ClassExclude("com.sun.*"),
                Modifier::ClassExclude("kotlin.jvm.internal.*"),
            ],
        )?;
        self.step = Some(request);
        Ok(())
    }
    pub fn on_pause(&mut self, vm: &mut Vm) -> Result<()> {
        if let Some(id) = self.step.take() {
            clear(vm, Kind::Step, id)?;
        }
        if self.until.take().is_some() {
            self.generation = None;
        }
        Ok(())
    }
}
