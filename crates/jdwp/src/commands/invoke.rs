//! Explicit invocations share the argument and result encodings. Object
//! construction uses ClassType.NewInstance, never a direct call to <init>.
use crate::{Connection, Value};
use anyhow::{Result, ensure};
use std::{error::Error, fmt};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invocation {
    Instance(u64),
    Static,
    Constructor,
}

/// A throwable in the target is distinct from a transport failure.
#[derive(Debug)]
pub struct Thrown {
    pub object: u64,
}
impl fmt::Display for Thrown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Invocation threw a JVM exception (object {})",
            self.object
        )
    }
}
impl Error for Thrown {}

impl Connection {
    pub fn invoke(
        &mut self,
        thread: u64,
        object: Option<u64>,
        class: u64,
        method: u64,
        args: &[Value],
    ) -> Result<Value> {
        self.invoke_as(
            thread,
            object.map_or(Invocation::Static, Invocation::Instance),
            class,
            method,
            args,
        )
    }

    /// Invoke on a suspended event thread only. All frame IDs expire on
    /// invocation, even when an exception is thrown. Re-fetch before use.
    pub fn invoke_as(
        &mut self,
        thread: u64,
        kind: Invocation,
        class: u64,
        method: u64,
        args: &[Value],
    ) -> Result<Value> {
        ensure!(args.len() <= 255, "Too many JVM method arguments");
        let (set, cmd) = match kind {
            Invocation::Instance(_) => (9, 6),
            Invocation::Static => (3, 3),
            Invocation::Constructor => (3, 4),
        };
        let mut r = self.query(set, cmd, |w| {
            if let Invocation::Instance(object) = kind {
                w.object(object);
                w.object(thread);
                w.class(class);
            } else {
                w.class(class);
                w.object(thread);
            }
            w.method(method);
            w.u32(args.len() as u32);
            for arg in args {
                w.value(arg, true)
            }
            w.u32(1); // INVOKE_SINGLE_THREADED
        })?;
        let value = r.tagged()?;
        if let Some(object) = r.tagged()?.object() {
            return Err(Thrown { object }.into());
        }
        Ok(value)
    }
}
