use super::{Memory, SnapshotOptions};
use crate::vm::{Vm, type_name};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::HashMap;

impl Memory {
    fn gc(&mut self, vm: &mut Vm, thread: u64, cycles: usize) -> Result<()> {
        self.release(vm)?;
        let system = vm
            .wire
            .classes_by_signature("Ljava/lang/System;")?
            .into_iter()
            .find(|c| c.prepared())
            .context("java.lang.System is not loaded")?;
        let gc = vm
            .methods(system.id)?
            .iter()
            .find(|m| m.is_static() && m.name == "gc" && m.signature == "()V")
            .context("Missing System.gc()")?
            .id;
        for _ in 0..cycles {
            vm.wire.invoke(thread, None, system.id, gc, &[])?;
        }
        Ok(())
    }

    pub(super) fn snapshot(
        &mut self,
        vm: &mut Vm,
        thread: u64,
        opt: SnapshotOptions,
    ) -> Result<Value> {
        let limit = opt.limit.unwrap_or(30);
        let cycles = opt.gc_cycles.unwrap_or(3);
        let min = opt.min_delta.unwrap_or(1);
        let prefixes = opt.include_package_prefixes.unwrap_or_default();
        ensure!(
            (1..=500).contains(&limit),
            "limit must be between 1 and 500."
        );
        ensure!(
            (1..=10).contains(&cycles),
            "gcCycles must be between 1 and 10."
        );
        ensure!(min > 0, "minDelta must be positive.");
        ensure!(prefixes.len() <= 256, "Too many package filters");
        if let Some(key) = &opt.baseline_id {
            ensure!(
                self.baselines.iter().any(|(id, _)| id == key),
                "Unknown snapshot '{key}' in this debug session."
            );
        }
        if opt.gc_before.unwrap_or(true) {
            self.gc(vm, thread, cycles)?;
        }
        let classes = vm.wire.classes()?;
        let ids = classes.iter().map(|c| c.id).collect::<Vec<_>>();
        let mut counts = HashMap::new();
        // Retain only non-zero counts. A missing class and an unloaded class
        // both have a zero baseline when measuring positive growth.
        for chunk in ids.chunks(32768) {
            for (&class, count) in chunk.iter().zip(vm.wire.instance_counts(chunk)?) {
                if count != 0 {
                    counts.insert(class, count);
                }
            }
        }
        self.serial += 1;
        let id = format!("s{}", self.serial);
        let mut result = json!({"snapshotId":id,"truncated":false,"classes":[]});
        if let Some(key) = opt.baseline_id {
            let baseline = &self
                .baselines
                .iter()
                .find(|(k, _)| *k == key)
                .context("Snapshot expired")?
                .1;
            let mut candidates = Vec::new();
            for class in &classes {
                let count = counts.get(&class.id).copied().unwrap_or_default();
                let before = baseline.get(&class.id).copied().unwrap_or_default();
                let delta = count.saturating_sub(before);
                if delta < min {
                    continue;
                }
                let name = type_name(&class.signature);
                if !prefixes.is_empty() && !prefixes.iter().any(|p| name.starts_with(p)) {
                    continue;
                }
                let platform = ["java.", "javax.", "sun.", "jdk.", "com.sun."]
                    .iter()
                    .any(|prefix| name.starts_with(prefix));
                candidates.push((
                    platform,
                    std::cmp::Reverse(delta),
                    name,
                    class.id,
                    count,
                    before,
                ));
            }
            candidates.sort_unstable();
            result["truncated"] = json!(candidates.len() > limit);
            let mut rows = vec![];
            for (_, std::cmp::Reverse(delta), name, ty, count, before) in
                candidates.into_iter().take(limit)
            {
                let handle = self.issue_type(&name, ty)?;
                rows.push(json!({"typeHandle":handle,"name":name,"count":count,"baselineCount":before,"delta":delta}));
            }
            result["baselineId"] = json!(key);
            result["classes"] = rows.into();
        }
        self.baselines.push_back((id, counts));
        while self.baselines.len() > 16
            || (self.baselines.len() > 1
                && self
                    .baselines
                    .iter()
                    .map(|(_, rows)| rows.len())
                    .sum::<usize>()
                    > 350_000)
        {
            self.baselines.pop_front();
        }
        Ok(result)
    }

    pub(super) fn instances(&mut self, vm: &mut Vm, handle: &str, limit: u32) -> Result<Value> {
        ensure!((1..=50).contains(&limit), "limit must be between 1 and 50.");
        let class = self.resolve_type(handle)?;
        let ty = vm.class_name(class)?;
        let total = vm.wire.instance_counts(&[class])?[0];
        let instances = vm.wire.instances(class, limit)?;
        let mut rows = Vec::new();
        for object in instances {
            rows.push(json!({"handle":self.issue(vm,object)?}));
        }
        let mut result = Self::type_hints(vm, class)?;
        result["typeName"] = json!(ty);
        result["totalCount"] = json!(total);
        result["truncated"] = json!(total > rows.len() as u64);
        result["instances"] = rows.into();
        Ok(result)
    }
}
