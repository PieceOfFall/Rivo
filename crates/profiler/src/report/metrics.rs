use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub(crate) enum Allocation {
    Weighted(u64),
    Refill { tlab: u64, object: u64 },
    Outside(u64),
}

#[derive(Clone, Copy)]
pub(crate) enum Monitor {
    Park,
    Enter,
    Wait,
}

#[derive(Clone, Copy)]
pub(crate) enum Sample {
    Cpu { native: bool },
    Allocation(u64, Allocation),
    Monitor(Monitor, u64),
}

pub(super) fn add(dst: &mut u64, amount: u64) -> Result<()> {
    *dst = dst
        .checked_add(amount)
        .context("JFR metric exceeds 64 bits")?;
    Ok(())
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Bytes {
    samples: u64,
    weighted_bytes: u64,
    tlab_refills: u64,
    tlab_bytes: u64,
    refill_object_bytes: u64,
    outside_tlab: u64,
    outside_tlab_bytes: u64,
}

impl Bytes {
    pub fn push(&mut self, event: Allocation) -> Result<()> {
        match event {
            Allocation::Weighted(n) => {
                self.samples += 1;
                add(&mut self.weighted_bytes, n)
            }
            Allocation::Refill { tlab, object } => {
                self.tlab_refills += 1;
                add(&mut self.tlab_bytes, tlab)?;
                add(&mut self.refill_object_bytes, object)
            }
            Allocation::Outside(n) => {
                self.outside_tlab += 1;
                add(&mut self.outside_tlab_bytes, n)
            }
        }
    }

    // Multiple event types can measure the same allocations. Keep the
    // populations separate, even for ranking.
    pub fn rank(&self) -> (u64, u128) {
        (
            self.weighted_bytes,
            u128::from(self.tlab_bytes) + u128::from(self.outside_tlab_bytes),
        )
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Gc {
    collections: u64,
    duration_nanos: u64,
    pause_nanos: u64,
    longest_pause_nanos: u64,
}

impl Gc {
    pub fn push(&mut self, duration: u64, pause: u64, longest: u64) -> Result<()> {
        self.collections += 1;
        add(&mut self.duration_nanos, duration)?;
        add(&mut self.pause_nanos, pause)?;
        self.longest_pause_nanos = self.longest_pause_nanos.max(longest);
        Ok(())
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Blocking {
    count: u64,
    duration_nanos: u64,
    longest_nanos: u64,
}
#[derive(Default, Serialize)]
pub(super) struct Contention {
    enter: Blocking,
    wait: Blocking,
    park: Blocking,
}

impl Contention {
    pub fn push(&mut self, kind: Monitor, duration: u64) -> Result<()> {
        let item = match kind {
            Monitor::Park => &mut self.park,
            Monitor::Wait => &mut self.wait,
            Monitor::Enter => &mut self.enter,
        };
        item.count += 1;
        item.longest_nanos = item.longest_nanos.max(duration);
        add(&mut item.duration_nanos, duration)
    }

    pub fn rank(&self) -> u128 {
        u128::from(self.park.duration_nanos)
            + u128::from(self.wait.duration_nanos)
            + u128::from(self.enter.duration_nanos)
    }
}

#[derive(Default)]
pub(super) struct Load {
    count: u64,
    user: f64,
    system: f64,
    machine: f64,
}
impl Load {
    pub fn push(&mut self, user: f64, system: f64, machine: f64) {
        self.count += 1;
        self.user += user;
        self.system += system;
        self.machine += machine;
    }

    pub fn json(&self) -> Value {
        if self.count == 0 {
            return json!({"count":0});
        }
        let n = self.count as f64;
        json!({"count":self.count, "jvmUser":self.user/n,"jvmSystem":self.system/n,
            "machineTotal":self.machine/n})
    }
}
