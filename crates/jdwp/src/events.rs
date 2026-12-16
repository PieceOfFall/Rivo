use crate::{
    Class, Connection, Location, Value,
    packet::{Reader, Writer},
};
use anyhow::{Result, bail, ensure};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Policy {
    None = 0,
    Thread = 1,
    All = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Step = 1,
    Breakpoint = 2,
    Exception = 4,
    ThreadStart = 6,
    ThreadDeath = 7,
    ClassPrepare = 8,
    ClassUnload = 9,
    MethodEntry = 40,
    MethodExit = 41,
    MethodReturn = 42,
    VmStart = 90,
    VmDeath = 99,
}
impl Kind {
    fn read(id: u8) -> Result<Self> {
        Ok(match id {
            1 => Self::Step,
            2 => Self::Breakpoint,
            4 => Self::Exception,
            6 => Self::ThreadStart,
            7 => Self::ThreadDeath,
            8 => Self::ClassPrepare,
            9 => Self::ClassUnload,
            40 => Self::MethodEntry,
            41 => Self::MethodExit,
            42 => Self::MethodReturn,
            90 => Self::VmStart,
            99 => Self::VmDeath,
            _ => bail!("Unexpected JVM event kind {id}"),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u32)]
pub enum Step {
    Into = 0,
    Over = 1,
    Out = 2,
}

pub enum Modifier<'a> {
    Count(u32),
    Thread(u64),
    Class(u64),
    ClassMatch(&'a str),
    ClassExclude(&'a str),
    At(Location),
    Exception {
        class: u64,
        caught: bool,
        uncaught: bool,
    },
    Step {
        thread: u64,
        depth: Step,
    },
}
impl Modifier<'_> {
    fn encode(&self, w: &mut Writer) {
        match self {
            Self::Count(count) => {
                w.byte(1);
                w.u32(*count)
            }
            Self::Thread(thread) => {
                w.byte(3);
                w.object(*thread)
            }
            Self::Class(class) => {
                w.byte(4);
                w.class(*class)
            }
            Self::ClassMatch(name) => {
                w.byte(5);
                w.string(name)
            }
            Self::ClassExclude(name) => {
                w.byte(6);
                w.string(name)
            }
            Self::At(loc) => {
                w.byte(7);
                w.location(*loc)
            }
            Self::Exception {
                class,
                caught,
                uncaught,
            } => {
                w.byte(8);
                w.class(*class);
                w.byte((*caught).into());
                w.byte((*uncaught).into())
            }
            Self::Step { thread, depth } => {
                w.byte(10);
                w.object(*thread);
                w.u32(1);
                w.u32(*depth as u32)
            }
        }
    }
}

#[derive(Debug)]
pub struct Batch {
    pub policy: Policy,
    pub events: Vec<Event>,
}
#[derive(Debug)]
pub struct Event {
    pub kind: Kind,
    pub request: u32,
    pub thread: u64,
    pub location: Option<Location>,
    pub prepared: Option<Class>,
    pub value: Option<Value>,
    pub catch_location: Option<Location>,
    pub unloaded: Option<String>,
}
impl Event {
    fn read(r: &mut Reader) -> Result<Self> {
        let kind = Kind::read(r.byte()?)?;
        let request = r.u32()?;
        let thread = match kind {
            Kind::VmDeath | Kind::ClassUnload => 0,
            _ => r.object()?,
        };
        let mut event = Self {
            kind,
            request,
            thread,
            location: None,
            prepared: None,
            value: None,
            catch_location: None,
            unloaded: None,
        };
        match kind {
            Kind::ClassPrepare => {
                event.prepared = Some(Class {
                    type_tag: r.byte()?,
                    id: r.class()?,
                    signature: r.string()?,
                    status: r.u32()?,
                });
            }
            Kind::ClassUnload => event.unloaded = Some(r.string()?),
            Kind::Step
            | Kind::Breakpoint
            | Kind::MethodEntry
            | Kind::MethodExit
            | Kind::MethodReturn
            | Kind::Exception => {
                event.location = Some(r.location()?);
                if matches!(kind, Kind::MethodReturn | Kind::Exception) {
                    event.value = Some(r.tagged()?);
                }
                if kind == Kind::Exception {
                    let location = r.location()?;
                    event.catch_location = (location.class != 0).then_some(location);
                }
            }
            _ => {}
        }
        Ok(event)
    }
}
impl Connection {
    pub fn request_event(
        &mut self,
        kind: Kind,
        policy: Policy,
        mods: &[Modifier<'_>],
    ) -> Result<u32> {
        ensure!(mods.len() <= 512, "Too many JVM event filters");
        self.query(15, 1, |w| {
            w.byte(kind as u8);
            w.byte(policy as u8);
            w.u32(mods.len() as u32);
            for m in mods {
                m.encode(w)
            }
        })?
        .u32()
    }

    pub fn clear_event(&mut self, kind: Kind, request: u32) -> Result<()> {
        self.query(15, 2, |w| {
            w.byte(kind as u8);
            w.u32(request);
        })?;
        Ok(())
    }
    pub fn next_event(&mut self, wait: Duration) -> Result<Option<Batch>> {
        let Some(mut r) = self.next_packet(wait)? else {
            return Ok(None);
        };
        let policy = match r.byte()? {
            0 => Policy::None,
            1 => Policy::Thread,
            2 => Policy::All,
            p => bail!("Unexpected JVM event suspend policy {p}"),
        };
        let count = r.count(65536)?;
        let events = (0..count)
            .map(|_| Event::read(&mut r))
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(Batch { policy, events }))
    }
}
