//! JVM type relationships for overloads, casts and checked writes.
//! Never trust a descriptor alone when two loaders define the same class.
mod names;
use super::arithmetic;
use crate::vm::{Vm, type_name};
use anyhow::{Context, Result, ensure};
use rivo_java_se::descriptor;
use rivo_jdwp::{Class, Value};
use std::collections::{HashSet, VecDeque};

impl Vm {
    pub(super) fn loaded(&mut self, signature: &str) -> Result<Option<Class>> {
        let classes = self.wire.classes_by_signature(signature)?;
        ensure!(
            classes.len() <= 1,
            "Class {} is loaded by multiple class loaders",
            type_name(signature)
        );
        Ok(classes.into_iter().next())
    }

    pub(super) fn actual_type(&mut self, v: Value) -> Result<String> {
        Ok(match v {
            Value::Object { id: 0, .. } => String::new(),
            Value::Object { id, .. } => {
                let (_, class) = self.wire.object_type(id)?;
                self.wire.signature(class)?
            }
            _ => char::from(v.tag()).to_string(),
        })
    }

    /// Empty source denotes the null type. A nested array can widen to
    /// Object[], but the immediate primitive component never widens.
    pub(super) fn convertible(&mut self, mut from: &str, mut to: &str) -> Result<bool> {
        if from.is_empty() {
            return Ok(to.starts_with(['[', 'L']));
        }
        if from.len() == 1 || to.len() == 1 {
            return Ok(from == to || descriptor::widens(from, to));
        }
        while let (Some(left), Some(right)) = (from.strip_prefix('['), to.strip_prefix('[')) {
            from = left;
            to = right;
        }
        if from == to && from.len() == 1 {
            return Ok(true);
        }
        if from.len() == 1 || to.len() == 1 || to.starts_with('[') {
            return Ok(false);
        }
        if to == "Ljava/lang/Object;" {
            return Ok(true);
        }
        if from.starts_with('[') {
            return Ok(matches!(
                to,
                "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;"
            ));
        }
        let Some(start) = self.loaded(from)? else {
            return Ok(false);
        };
        if from == to {
            return Ok(true);
        }
        let Some(expected) = self.loaded(to)? else {
            return Ok(false);
        };
        let mut queue = VecDeque::from([(start.type_tag, start.id)]);
        let mut seen = HashSet::new();
        while let Some((kind, id)) = queue.pop_front() {
            if id == expected.id {
                return Ok(true);
            }
            if id == 0 || !seen.insert(id) {
                continue;
            }
            ensure!(seen.len() <= 256, "JVM type hierarchy is too large");
            if kind == 1 {
                queue.push_back((1, self.wire.superclass(id)?));
            }
            if expected.type_tag == 2 {
                let interfaces = self.wire.interfaces(id)?;
                ensure!(
                    interfaces.len() + queue.len() <= 1024,
                    "Too many JVM interfaces"
                );
                queue.extend(interfaces.into_iter().map(|i| (2, i)));
            }
        }
        Ok(false)
    }

    pub(super) fn checked_value(&mut self, value: Value, signature: &str) -> Result<Value> {
        if matches!(value, Value::Object { .. }) || signature.starts_with(['[', 'L']) {
            let from = self.actual_type(value)?;
            ensure!(
                self.convertible(&from, signature)?,
                "Cannot assign '{}' to '{}'",
                type_name(&from),
                type_name(signature)
            );
        }
        arithmetic::coerce(value, signature)
    }

    pub(super) fn type_id(&mut self, signature: &str) -> Result<u64> {
        let ty = self
            .loaded(signature)?
            .with_context(|| format!("Class '{}' is not loaded", type_name(signature)))?;
        ensure!(
            ty.prepared() || ty.type_tag == 3,
            "Class '{}' is not prepared",
            type_name(signature)
        );
        Ok(ty.id)
    }
}

pub(super) const WRAPPERS: [(&str, &str); 9] = [
    ("B", "Ljava/lang/Byte;"),
    ("S", "Ljava/lang/Short;"),
    ("C", "Ljava/lang/Character;"),
    ("I", "Ljava/lang/Integer;"),
    ("J", "Ljava/lang/Long;"),
    ("F", "Ljava/lang/Float;"),
    ("D", "Ljava/lang/Double;"),
    ("Z", "Ljava/lang/Boolean;"),
    ("V", "Ljava/lang/Void;"),
];

pub(super) fn wrapper(descriptor: &str) -> Option<&'static str> {
    WRAPPERS
        .iter()
        .find_map(|&(p, w)| (p == descriptor).then_some(w))
}
