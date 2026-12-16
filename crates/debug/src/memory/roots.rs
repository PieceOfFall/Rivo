//! Walk bounded JDWP referring objects in breadth-first order. A static
//! field is only reported after comparing the live field value. Absence of
//! a referrer alone does not imply a GC root (e.g. JNI and VM-private roots).
use super::Memory;
use crate::vm::Vm;
use anyhow::{Context, Result, ensure};
use rivo_jdwp::Value;
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    time::{Duration, Instant},
};

const MAX_NODES: usize = 192;
const MAX_DEPTH: usize = 8;
const MAX_PARENTS: u32 = 16;

struct Walk {
    local: HashSet<u64>,
    hints: BTreeMap<u64, Json>,
    truncated: bool,
    started: Instant,
    remaining: usize,
}

impl Memory {
    pub(super) fn roots(&mut self, vm: &mut Vm, handles: &[String]) -> Result<Json> {
        ensure!(
            (1..=10).contains(&handles.len()),
            "Supply from 1 to 10 object handles"
        );
        let objects = handles
            .iter()
            .map(|h| self.resolve(h))
            .collect::<Result<Vec<_>>>()?;
        let mut walk = Walk {
            local: vm.local_roots()?,
            hints: BTreeMap::new(),
            truncated: false,
            started: Instant::now(),
            remaining: MAX_NODES,
        };
        let mut trees = Vec::new();
        for object in objects {
            trees.push(self.tree(vm, object, &mut walk)?);
        }
        let hints = walk.hints.into_values().collect::<Vec<_>>();
        Ok(json!({"backend":"jdwp","trees":trees,"truncated":walk.truncated,"typeHints":hints}))
    }

    fn object_node(
        &mut self,
        vm: &mut Vm,
        object: Value,
        class: u64,
        walk: &mut Walk,
    ) -> Result<Json> {
        let name = vm.class_name(class)?;
        let ty = self.issue_type(&name, class)?;
        let handle = self.issue(vm, object)?;
        if let std::collections::btree_map::Entry::Vacant(slot) = walk.hints.entry(class) {
            let mut fields = Self::type_hints(vm, class)?;
            fields["typeName"] = json!(name);
            fields["typeHandle"] = json!(ty);
            slot.insert(fields);
        }
        Ok(json!({"handle":handle,"typeHandle":ty,"typeName":name}))
    }
    fn tree(&mut self, vm: &mut Vm, object: Value, walk: &mut Walk) -> Result<Json> {
        let first = object.object().context("A concrete object is required")?;
        let (_, ty) = vm.wire.object_type(first)?;
        let mut nodes = vec![json!({"id":1,"node":self.object_node(vm,object,ty,walk)?})];
        let mut pending = VecDeque::from([(first, 1usize, 0usize)]);
        let mut seen = HashSet::from([first]);
        let mut terminal = false;
        while let Some((current, parent, depth)) = pending.pop_front() {
            if walk.remaining == 0 || walk.started.elapsed() > Duration::from_secs(6) {
                walk.truncated = true;
                break;
            }
            if walk.local.contains(&current) {
                nodes.push(json!({"id":nodes.len()+1,"parentId":parent,"node":{"typeName":"Root"},"edge":{"kind":"reference"}}));
                terminal = true;
            }
            if depth >= MAX_DEPTH {
                walk.truncated = true;
                continue;
            }
            let mut refs = vm.wire.referrers(current, MAX_PARENTS + 1)?;
            if refs.len() > MAX_PARENTS as usize {
                walk.truncated = true;
                refs.truncate(MAX_PARENTS as usize);
            }
            for reference in refs {
                if walk.remaining == 0 {
                    walk.truncated = true;
                    break;
                }
                let Some(id) = reference.object() else {
                    continue;
                };
                if !seen.insert(id) {
                    continue;
                }
                let (kind, class) = vm.wire.object_type(id)?;
                let edge = if reference.tag() == b'c' {
                    let (_, ty) = vm.wire.reflected_type(id)?;
                    if static_reference(vm, ty, current)? {
                        terminal = true;
                        let node = self.object_node(vm, reference, ty, walk)?;
                        nodes.push(json!({"id":nodes.len()+1,"parentId":parent,"node":node,"edge":{"kind":"field","terminalReason":"static-field"}}));
                        walk.remaining -= 1;
                        continue;
                    }
                    "reference"
                } else if kind == 3 {
                    "array"
                } else {
                    "field"
                };
                let node = self.object_node(vm, reference, class, walk)?;
                let number = nodes.len() + 1;
                nodes.push(json!({"id":number,"parentId":parent,"node":node,"edge":{"kind":edge}}));
                pending.push_back((id, number, depth + 1));
                walk.remaining -= 1;
            }
        }
        if !terminal {
            walk.truncated = true;
        }
        Ok(json!({"nodes":nodes}))
    }
}

fn static_reference(vm: &mut Vm, class: u64, object: u64) -> Result<bool> {
    let fields = vm
        .wire
        .fields(class)?
        .into_iter()
        .filter(|field| field.is_static() && field.signature.starts_with(['L', '[']))
        .map(|field| field.id)
        .collect::<Vec<_>>();
    Ok(!fields.is_empty()
        && vm
            .wire
            .static_fields(class, &fields)?
            .iter()
            .any(|value| value.object() == Some(object)))
}
