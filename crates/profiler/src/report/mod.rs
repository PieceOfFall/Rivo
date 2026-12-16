mod metrics;
mod sites;
use crate::{Options, format::Frame};
use anyhow::{Result, ensure};
pub(crate) use metrics::{Allocation, Monitor, Sample};
use metrics::{Bytes, Contention, Gc, Load, add};
use rivo_java::Snapshot;
use serde_json::{Value, json};
use sites::{Catalog, Cpu, Sites};
use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap},
};

pub(crate) struct Report<'a> {
    limit: usize,
    catalog: Catalog<'a>,
    chunks: u64,
    versions: BTreeSet<String>,
    recorded_nanos: u64,
    size: u64,
    stack_frames: u64,
    samples: u64,
    native: u64,
    no_stack: u64,
    load: Load,
    gc: Gc,
    allocations: Bytes,
    classes: HashMap<String, Bytes>,
    names: usize,
    contention: Contention,
    cpu: Sites<Cpu>,
    memory: Sites<Bytes>,
    blocking: Sites<Contention>,
}

impl<'a> Report<'a> {
    pub fn new(db: &'a Snapshot, options: Options) -> Self {
        Self {
            limit: options.limit,
            catalog: Catalog::new(db, options.project_only),
            chunks: 0,
            versions: BTreeSet::new(),
            recorded_nanos: 0,
            size: 0,
            stack_frames: 0,
            samples: 0,
            native: 0,
            no_stack: 0,
            load: Load::default(),
            gc: Gc::default(),
            allocations: Bytes::default(),
            classes: HashMap::new(),
            names: 0,
            contention: Contention::default(),
            cpu: Sites::default(),
            memory: Sites::default(),
            blocking: Sites::default(),
        }
    }

    pub fn chunk(&mut self, minor: u16, nanos: u64, size: u64) -> Result<()> {
        self.chunks += 1;
        ensure!(self.chunks <= 256, "JFR file has more than 256 chunks");
        self.versions.insert(format!("2.{minor}"));
        self.size += size;
        self.catalog.chunk();
        add(&mut self.recorded_nanos, nanos)
    }
    pub fn load(&mut self, user: f64, system: f64, machine: f64) {
        self.load.push(user, system, machine)
    }
    pub fn collection(&mut self, duration: u64, pause: u64, longest: u64) -> Result<()> {
        self.gc.push(duration, pause, longest)
    }

    pub fn observe<'s>(
        &mut self,
        sample: Sample,
        stack: &[Frame],
        method: impl Fn(u64) -> Option<(&'s str, &'s str, &'s str)>,
        class: impl Fn(u64) -> Option<&'s str>,
    ) -> Result<()> {
        match sample {
            Sample::Cpu { native } => {
                self.native += u64::from(native);
                self.samples += 1;
                if stack.is_empty() {
                    self.no_stack += 1;
                }
            }
            Sample::Monitor(action, nanos) => self.contention.push(action, nanos)?,
            Sample::Allocation(object, bytes) => {
                self.allocations.push(bytes)?;
                let name = sites::class_name(class(object).unwrap_or("<unknown>"))?;
                if !self.classes.contains_key(&name) {
                    self.names += name.len();
                    ensure!(
                        self.names <= 4 << 20 && self.classes.len() < 32768,
                        "Too many allocated JFR types"
                    );
                }
                self.classes.entry(name).or_default().push(bytes)?;
            }
        }
        for (depth, frame) in stack.iter().enumerate() {
            self.stack_frames += 1;
            ensure!(
                self.stack_frames <= 32_000_000,
                "JFR stack traversal limit exceeded"
            );
            let Some(id) = self.catalog.resolve(frame.method, &method)? else {
                continue;
            };
            match sample {
                Sample::Cpu { .. } => {
                    if self.cpu.already_seen(id, self.samples) {
                        continue;
                    }
                    let stats = self.cpu.entry(id, frame.line)?;
                    stats.last_sample = self.samples;
                    stats.total_samples += 1;
                    stats.self_samples += u64::from(depth == 0);
                }
                Sample::Monitor(kind, nanos) => {
                    self.blocking.entry(id, frame.line)?.push(kind, nanos)?;
                    break;
                }
                Sample::Allocation(_, event) => {
                    self.memory.entry(id, frame.line)?.push(event)?;
                    break;
                }
            }
        }
        Ok(())
    }

    pub fn finish(self) -> Value {
        let mut classes = self.classes.iter().collect::<Vec<_>>();
        classes.sort_unstable_by_key(|(name, count)| (Reverse(count.rank()), *name));
        let by_class = classes
            .into_iter()
            .take(self.limit)
            .map(|(name, count)| {
                let mut item = json!(count);
                item["className"] = name.clone().into();
                item
            })
            .collect::<Vec<_>>();
        let mut warnings = Vec::new();
        if self.samples.saturating_sub(self.no_stack) < 10 {
            warnings.push("Fewer than 10 CPU samples with stacks. Record a longer workload before ranking methods.");
        }
        let mut value = json!({
            "warnings":warnings,
            "recording":{"versions":self.versions,"chunks":self.chunks,"bytes":self.size,"recordedNanos":self.recorded_nanos},
            "cpu":{"javaSamples":self.samples-self.native,"nativeSamples":self.native,"missingStacks":self.no_stack,"load":self.load.json(),"hotspots":self.cpu.top(&self.catalog,self.limit)},
            "gc":self.gc,"allocations":self.allocations,"contention":self.contention
        });
        value["allocations"]["byClass"] = by_class.into();
        value["allocations"]["sites"] = self.memory.top(&self.catalog, self.limit).into();
        value["contention"]["sites"] = self.blocking.top(&self.catalog, self.limit).into();
        value
    }
}
