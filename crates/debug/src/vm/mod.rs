//! Session-local metadata. Stack frames are deliberately not cached. Resume,
//! stepping and invoking methods can all invalidate a JVM frame ID.
mod sources;
mod threads;

use anyhow::{Context, Result};
use rivo_jdwp::{Connection, Line, Location, Member, ProtocolError};
pub(crate) use sources::Sources;
use std::{collections::HashMap, sync::Arc};

pub(crate) struct Vm {
    pub wire: Connection,
    pub sources: Sources,
    names: HashMap<u64, String>,
    methods: HashMap<u64, Arc<Vec<Member>>>,
    lines: HashMap<(u64, u64), Arc<Vec<Line>>>,
}

pub(crate) fn type_name(descriptor: &str) -> String {
    let base = descriptor.trim_start_matches('[');
    let name = match base {
        "I" => "int",
        "Z" => "boolean",
        "S" => "short",
        "J" => "long",
        "B" => "byte",
        "C" => "char",
        "F" => "float",
        "D" => "double",
        "V" => "void",
        name => name
            .strip_prefix('L')
            .and_then(|s| s.strip_suffix(';'))
            .unwrap_or(name),
    };
    format!(
        "{}{}",
        name.replace('/', "."),
        "[]".repeat(descriptor.len() - base.len())
    )
}

pub(crate) fn no_metadata(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ProtocolError>()
        .is_some_and(|e| matches!(e.code, 101 | 511))
}

impl Vm {
    pub fn new(wire: Connection, sources: Sources) -> Self {
        Self {
            wire,
            sources,
            names: HashMap::new(),
            methods: HashMap::new(),
            lines: HashMap::new(),
        }
    }
    pub fn class_name(&mut self, class: u64) -> Result<String> {
        if let Some(name) = self.names.get(&class) {
            return Ok(name.clone());
        }
        let name = type_name(&self.wire.signature(class)?);
        if self.names.len() >= 16384 {
            self.names.clear()
        }
        self.names.insert(class, name.clone());
        Ok(name)
    }
    pub fn methods(&mut self, class: u64) -> Result<Arc<Vec<Member>>> {
        if let Some(items) = self.methods.get(&class) {
            return Ok(items.clone());
        }
        let items = Arc::new(self.wire.methods(class)?);
        if self.methods.len() >= 2048 {
            self.methods.clear()
        }
        self.methods.insert(class, items.clone());
        Ok(items)
    }
    pub fn method(&mut self, loc: Location) -> Result<Member> {
        self.methods(loc.class)?
            .iter()
            .find(|m| m.id == loc.method)
            .cloned()
            .context("JVM method not found")
    }
    pub fn lines(&mut self, class: u64, method: u64) -> Result<Arc<Vec<Line>>> {
        let key = (class, method);
        if let Some(items) = self.lines.get(&key) {
            return Ok(items.clone());
        }
        let items = Arc::new(match self.wire.line_table(class, method) {
            Ok(lines) => lines,
            Err(e) if no_metadata(&e) => Vec::new(),
            Err(e) => return Err(e),
        });
        if self.lines.len() >= 8192 {
            self.lines.clear()
        }
        self.lines.insert(key, items.clone());
        Ok(items)
    }
    pub fn line(&mut self, loc: Location) -> Result<Option<u32>> {
        if loc.offset == u64::MAX {
            return Ok(None);
        }
        let lines = self.lines(loc.class, loc.method)?;
        Ok(lines
            .iter()
            .rev()
            .find(|l| l.offset <= loc.offset)
            .and_then(|n| u32::try_from(n.line).ok())
            .filter(|n| *n > 0))
    }
}
