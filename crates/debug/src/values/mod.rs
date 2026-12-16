//! Structured JVM values, debugger paths and writable locations.
mod arithmetic;
mod expression;
mod methods;
mod render;
mod types;
mod watches;

use crate::vm::{Vm, no_metadata};
use anyhow::{Context, Result, bail, ensure};
use rivo_jdwp::{Frame, Member, Value};
use serde_json::json;

#[derive(Clone, Copy)]
enum WriteTarget {
    Local(u32),
    Field(u64, u64),
    Static(u64, u64),
    Array(u64, u32),
    Immutable,
}

#[derive(Clone)]
struct Binding {
    name: String,
    value: Value,
    signature: String,
    error: Option<String>,
    target: WriteTarget,
}
impl Binding {
    fn constant(name: &str, value: Value) -> Self {
        Self {
            name: name.to_owned(),
            value,
            signature: String::new(),
            error: None,
            target: WriteTarget::Immutable,
        }
    }
}

impl Vm {
    fn frame(&mut self, thread: u64, index: u32) -> Result<Frame> {
        let count = self.wire.frame_count(thread)?;
        ensure!(
            index < count,
            "Frame index {index} out of bounds. Available frames: 0-{}",
            count.saturating_sub(1)
        );
        self.wire
            .frames(thread, index, 1)?
            .into_iter()
            .next()
            .context("No such frame")
    }

    fn bindings(&mut self, thread: u64, frame: Frame) -> Result<Vec<Binding>> {
        let loc = frame.location;
        let mut bindings = vec![];
        if !self.method(loc)?.is_static() {
            let receiver = self.wire.this_object(thread, frame.id)?;
            if receiver.object().is_some() {
                bindings.push(Binding::constant("this", receiver));
            }
        }
        let variables = match self.wire.variables(loc.class, loc.method) {
            Ok(v) => v,
            Err(e) if no_metadata(&e) => return Ok(bindings),
            Err(e) => return Err(e),
        };
        let visible = variables
            .into_iter()
            .filter(|v| v.visible(loc.offset) && v.name != "this" && !v.name.starts_with("$i$"))
            .take(1024)
            .collect::<Vec<_>>();
        if visible.is_empty() {
            return Ok(bindings);
        }
        let slots = visible
            .iter()
            .map(|v| (v.slot, *v.signature.as_bytes().first().unwrap_or(&b'L')))
            .collect::<Vec<_>>();
        let values = self.wire.locals(thread, frame.id, &slots)?;
        bindings.extend(visible.into_iter().zip(values).map(|(var, value)| Binding {
            name: var.name,
            value,
            signature: var.signature,
            error: None,
            target: WriteTarget::Local(var.slot),
        }));
        Ok(bindings)
    }

    pub(crate) fn field_hierarchy(&mut self, class: u64) -> Result<Vec<(u64, Member)>> {
        let mut members = Vec::new();
        let mut class = class;
        for _ in 0..64 {
            if class == 0 {
                break;
            }
            members.extend(self.wire.fields(class)?.into_iter().map(|f| (class, f)));
            ensure!(members.len() <= 65536, "Too many fields in type hierarchy");
            match self.wire.superclass(class) {
                Ok(parent) => class = parent,
                Err(err)
                    if err
                        .downcast_ref::<rivo_jdwp::ProtocolError>()
                        .is_some_and(|e| e.code == 21) =>
                {
                    break;
                }
                Err(err) => return Err(err),
            }
        }
        Ok(members)
    }

    fn field_binding(
        &mut self,
        object: Option<u64>,
        class: u64,
        name: &str,
    ) -> Result<Option<Binding>> {
        let Some((declaring, field)) = self
            .field_hierarchy(class)?
            .into_iter()
            .find(|(_, f)| f.name == name && (object.is_some() || f.is_static()))
        else {
            return Ok(None);
        };
        let (value, mut target) = if field.is_static() {
            (
                self.wire.static_fields(declaring, &[field.id])?[0],
                WriteTarget::Static(declaring, field.id),
            )
        } else {
            let id = object.context("Instance field requires a receiver")?;
            (
                self.wire.object_fields(id, &[field.id])?[0],
                WriteTarget::Field(id, field.id),
            )
        };
        if field.flags & 0x10 != 0 {
            target = WriteTarget::Immutable;
        }
        Ok(Some(Binding {
            name: field.name,
            value,
            signature: field.signature,
            error: None,
            target,
        }))
    }

    fn element(&mut self, id: u64, index: u32) -> Result<Binding> {
        let length = self.wire.array_length(id)?;
        ensure!(
            index != length,
            "java.lang.IndexOutOfBoundsException : Invalid array range: {index} to {index}"
        );
        ensure!(
            index < length,
            "java.lang.IndexOutOfBoundsException : Invalid array index: {index}"
        );
        let (_, class) = self.wire.object_type(id)?;
        let signature = self.wire.signature(class)?;
        Ok(Binding {
            name: index.to_string(),
            value: self.wire.array_values(id, index, 1)?[0],
            signature: signature
                .strip_prefix('[')
                .context("Not an array")?
                .to_owned(),
            error: None,
            target: WriteTarget::Array(id, index),
        })
    }
    fn property(&mut self, parent: Value, name: &str) -> Result<Binding> {
        ensure!(
            !matches!(parent, Value::Object { id: 0, .. }),
            "java.lang.NullPointerException"
        );
        let id = parent
            .object()
            .context("Cannot read a property of a null or primitive value")?;
        let (kind, class) = self.wire.object_type(id)?;
        if kind == 3 {
            if name == "length" {
                return Ok(Binding::constant(
                    name,
                    Value::Int(self.wire.array_length(id)? as i32),
                ));
            }
            let raw = name
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(name);
            return self.element(id, raw.parse().context("Expected an array index")?);
        }
        self.field_binding(Some(id), class, name)?
            .with_context(|| format!("Field '{name}' not found."))
    }
    fn root_binding(&mut self, thread: u64, frame: Frame, name: &str) -> Result<Binding> {
        let bindings = self.bindings(thread, frame)?;
        if let Some(binding) = bindings.iter().find(|b| b.name == name) {
            return Ok(binding.clone());
        }
        let receiver = bindings
            .iter()
            .find(|b| b.name == "this")
            .and_then(|b| b.value.object());
        self.field_binding(receiver, frame.location.class, name)?
            .with_context(|| format!("Cannot find local variable '{name}'"))
    }
    fn path(
        &mut self,
        thread: u64,
        index: u32,
        path: &[String],
        enhanced: bool,
    ) -> Result<Binding> {
        ensure!(
            !path.is_empty(),
            "Path cannot be empty. Provide at least one property name."
        );
        ensure!(
            path.len() <= 32,
            "Provide a debugger path of 1 to 32 components"
        );
        let frame = self.frame(thread, index)?;
        let locals = self.bindings(thread, frame)?;
        let mut current = if let Some(local) = locals.iter().find(|b| b.name == path[0]) {
            local.clone()
        } else {
            let watches = self.watch_rows(frame, &locals)?;
            if let Some(watched) = watches.iter().find(|b| b.name == path[0]) {
                watched.clone()
            } else if enhanced {
                self.root_binding(thread, frame, &path[0])?
            } else {
                return Err(Self::missing(&path[0], 0, locals.iter().chain(&watches)));
            }
        };
        for (level, name) in path.iter().enumerate().skip(1) {
            let is_alias = name == "length"
                || name.starts_with('[')
                || (name.starts_with('0') && name.len() > 1)
                || name.starts_with('+');
            if (enhanced || !is_alias)
                && let Ok(found) = self.property(current.value, name)
            {
                current = found;
                continue;
            }
            let children = self.children(current.value)?;
            if let Some(child) = children.iter().find(|c| c.name == *name) {
                current = self.property(current.value, &child.name)?;
                continue;
            }
            return Err(Self::missing(name, level, children.iter()));
        }
        Ok(current)
    }

    fn missing<'a>(
        name: &str,
        level: usize,
        items: impl Iterator<Item = &'a Binding>,
    ) -> anyhow::Error {
        let names = items
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        anyhow::anyhow!(
            "Property '{name}' not found at path level {level}. Available properties: [{names}]"
        )
    }

    pub(crate) fn assign(
        &mut self,
        thread: u64,
        index: u32,
        path: &[String],
        expression: &str,
        enhanced: bool,
    ) -> Result<serde_json::Value> {
        let binding = self.path(thread, index, path, enhanced)?;
        ensure!(
            !matches!(binding.target, WriteTarget::Immutable),
            "Cannot modify this value"
        );
        let old = self.display(binding.value)?;
        let value = self.evaluate_value(thread, index, expression, false)?;
        let value = self.checked_value(value, &binding.signature)?;
        self.write_target(thread, index, binding.target, value)?;
        // A watch's own index can change as a result of this write.
        // The acknowledged value belongs to the original destination.
        let new = self.display(value)?;
        Ok(json!({"path":path,"oldValue":old,"newValue":new,"applied":true}))
    }

    fn write_target(
        &mut self,
        thread: u64,
        index: u32,
        target: WriteTarget,
        value: Value,
    ) -> Result<()> {
        match target {
            WriteTarget::Local(slot) => {
                let frame = self.frame(thread, index)?;
                self.wire.set_local(thread, frame.id, slot, &value)?
            }
            WriteTarget::Static(class, id) => self.wire.set_static_field(class, id, &value)?,
            WriteTarget::Array(array, idx) => self.wire.set_array_element(array, idx, &value)?,
            WriteTarget::Field(object, id) => self.wire.set_field(object, id, &value)?,
            WriteTarget::Immutable => bail!("Cannot modify this value"),
        }
        Ok(())
    }
}

// A verified local reference is a root even if no heap object refers to it.
impl Vm {
    pub(crate) fn local_roots(&mut self) -> Result<std::collections::HashSet<u64>> {
        let mut objects = std::collections::HashSet::new();
        let mut remaining = 256u32;
        for thread in self.wire.threads()?.into_iter().take(32) {
            if remaining == 0 {
                break;
            }
            let Ok(count) = self.wire.frame_count(thread) else {
                continue;
            };
            let length = count.min(32).min(remaining);
            if length == 0 {
                continue;
            }
            let Ok(frames) = self.wire.frames(thread, 0, length as i32) else {
                continue;
            };
            remaining -= length;
            for frame in frames {
                if let Ok(bindings) = self.bindings(thread, frame) {
                    objects.extend(bindings.into_iter().filter_map(|v| v.value.object()));
                }
            }
        }
        Ok(objects)
    }
}
