//! Memory queries are session-scoped. A caller cannot turn an arbitrary
//! number into a JVM reference. Only handles issued by this session resolve.
mod fields;
mod roots;
mod snapshots;

use crate::vm::Vm;
use anyhow::{Context, Result, ensure};
use rivo_jdwp::Value;
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotOptions {
    baseline_id: Option<String>,
    gc_before: Option<bool>,
    gc_cycles: Option<usize>,
    limit: Option<usize>,
    min_delta: Option<u64>,
    include_package_prefixes: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldRead {
    handle: Option<String>,
    type_handle: Option<String>,
    field_path: Option<String>,
    label: Option<String>,
}

pub enum MemoryQuery {
    Snapshot(SnapshotOptions),
    Instances {
        ty: String,
        limit: u32,
    },
    Fields {
        reads: Vec<FieldRead>,
        groups: Vec<String>,
    },
    Roots(Vec<String>),
}
impl MemoryQuery {
    pub(crate) fn collects(&self) -> bool {
        matches!(self,Self::Snapshot(opt) if opt.gc_before.unwrap_or(true))
    }
}

#[derive(Default)]
pub(crate) struct Memory {
    serial: u64,
    baselines: VecDeque<(String, HashMap<u64, u64>)>,
    types: HashMap<String, u64>,
    objects: HashMap<String, Value>,
}

impl Memory {
    pub fn run(
        &mut self,
        vm: &mut Vm,
        thread: u64,
        query: MemoryQuery,
    ) -> Result<serde_json::Value> {
        match query {
            MemoryQuery::Snapshot(opt) => self.snapshot(vm, thread, opt),
            MemoryQuery::Instances { ty, limit } => self.instances(vm, &ty, limit),
            MemoryQuery::Fields { reads, groups } => self.read(vm, reads, groups),
            MemoryQuery::Roots(handles) => self.roots(vm, &handles),
        }
    }
    fn issue_type(&mut self, name: &str, id: u64) -> Result<String> {
        let token = format!("{name}@{id}");
        ensure!(
            self.types.len() < 8192 || self.types.contains_key(&token),
            "Too many JVM type handles"
        );
        self.types.insert(token.clone(), id);
        Ok(token)
    }
    fn issue(&mut self, vm: &mut Vm, value: Value) -> Result<String> {
        let id = value.object().context("A null object has no handle")?;
        let handle = format!("@{id}");
        if !self.objects.contains_key(&handle) {
            ensure!(
                self.objects.len() < 4096,
                "Object handle limit reached. Collect a fresh GC snapshot."
            );
            vm.wire.pin(id, true)?;
            self.objects.insert(handle.clone(), value);
        }
        Ok(handle)
    }
    fn resolve(&self, handle: &str) -> Result<Value> {
        self.objects
            .get(handle)
            .copied()
            .with_context(|| format!("Object handle '{handle}' not found."))
    }
    fn resolve_type(&self, handle: &str) -> Result<u64> {
        self.types
            .get(handle)
            .copied()
            .with_context(|| format!("Type handle '{handle}' not found."))
    }
    fn release(&mut self, vm: &mut Vm) -> Result<()> {
        for (_, object) in self.objects.drain() {
            if let Some(id) = object.object() {
                vm.wire.pin(id, false)?;
            }
        }
        Ok(())
    }
}
