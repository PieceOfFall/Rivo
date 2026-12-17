//! Read local variables and fields without invoking methods in the target VM.
//! Cache type metadata across stops, keep object IDs scoped to a single stop.
use anyhow::{Context, Result, ensure};
use rivo_jdwp::{Connection, Frame, Value, Variable};
use std::collections::HashMap;

#[derive(Default)]
pub struct Metadata {
    locals: HashMap<(u64, u64), Vec<Variable>>,
    classes: HashMap<u64, String>,
    fields: HashMap<u64, HashMap<String, u64>>,
}

pub struct Stop<'a> {
    vm: &'a mut Connection,
    info: &'a mut Metadata,
    thread: u64,
    frame: Frame,
    locals: HashMap<String, Value>,
    classes: HashMap<u64, u64>,
}

impl<'a> Stop<'a> {
    pub fn new(vm: &'a mut Connection, info: &'a mut Metadata, thread: u64, frame: Frame) -> Self {
        Self {
            vm,
            info,
            thread,
            frame,
            locals: HashMap::new(),
            classes: HashMap::new(),
        }
    }

    pub fn caller(&mut self) -> Result<Frame> {
        self.vm
            .frames(self.thread, 1, 1)?
            .into_iter()
            .next()
            .context("Missing caller")
    }

    pub fn type_name(&mut self, class: u64) -> Result<String> {
        if let Some(name) = self.info.classes.get(&class) {
            return Ok(name.clone());
        }
        let name = super::class_name(&self.vm.signature(class)?);
        self.info.classes.insert(class, name.clone());
        Ok(name)
    }

    fn class(&mut self, id: u64) -> Result<u64> {
        if let Some(&class) = self.classes.get(&id) {
            return Ok(class);
        }
        let (_, class) = self.vm.object_type(id)?;
        self.classes.insert(id, class);
        Ok(class)
    }

    pub fn local_at(&mut self, frame: Frame, name: &str) -> Result<Value> {
        let loc = frame.location;
        let variables = match self.info.locals.entry((loc.class, loc.method)) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(self.vm.variables(loc.class, loc.method)?)
            }
        };
        let var = variables
            .iter()
            .filter(|v| v.name == name && v.visible(loc.offset))
            .max_by_key(|v| v.offset)
            .with_context(|| format!("Lost local {name} at {loc:?}"))?;
        let tag = *var
            .signature
            .as_bytes()
            .first()
            .context("Missing variable type")?;
        let values = self.vm.locals(self.thread, frame.id, &[(var.slot, tag)])?;
        values.first().copied().context("Missing local value")
    }

    fn field(&mut self, value: Value, name: &str) -> Result<Value> {
        let Some(id) = value.object() else {
            return Ok(Value::Void);
        };
        let class = self.class(id)?;
        if !self.info.fields.contains_key(&class) {
            let mut fields = HashMap::new();
            let mut owner = class;
            while owner != 0 {
                for f in self.vm.fields(owner)? {
                    if !f.is_static() {
                        fields.entry(f.name).or_insert(f.id);
                    }
                }
                owner = self.vm.superclass(owner)?;
            }
            self.info.fields.insert(class, fields);
        }
        let Some(field) = self.info.fields[&class].get(name) else {
            return Ok(Value::Void);
        };
        let values = self.vm.object_fields(id, &[*field])?;
        values.first().copied().context("Missing field value")
    }

    pub fn read(&mut self, path: &str) -> Result<Value> {
        let mut steps = path.split('.');
        let root = steps.next().context("Missing variable name")?;
        let mut value = if let Some(&v) = self.locals.get(root) {
            v
        } else {
            let v = if root == "this" {
                self.vm.this_object(self.thread, self.frame.id)?
            } else {
                self.local_at(self.frame, root)?
            };
            self.locals.insert(root.to_owned(), v);
            v
        };
        for field in steps {
            value = self.field(value, field)?;
        }
        Ok(value)
    }

    pub fn display(&mut self, value: Value) -> Result<String> {
        Ok(match value {
            Value::Void | Value::Object { id: 0, .. } => "-".into(),
            Value::Object { tag: b's', id } => self.vm.string_value(id)?,
            Value::Object { id, .. } => {
                let class = self.class(id)?;
                format!("{}@{id}", self.type_name(class)?)
            }
            Value::Bool(v) => v.to_string(),
            Value::Byte(v) => v.to_string(),
            Value::Short(v) => v.to_string(),
            Value::Int(v) => v.to_string(),
            Value::Long(v) => v.to_string(),
            Value::Char(v) => String::from_utf16_lossy(&[v]),
            Value::Float(v) => v.to_string(),
            Value::Double(v) => v.to_string(),
        })
    }

    pub fn text(&mut self, path: &str) -> Result<String> {
        let value = self.read(path)?;
        self.display(value)
    }

    pub fn size(&mut self, path: &str) -> Result<String> {
        let list = self.read(path)?;
        let Some(id) = list.object() else {
            return Ok("-".into());
        };
        let class = self.class(id)?;
        let name = self.type_name(class)?;
        if name.ends_with("EmptyList") {
            return Ok("0".into());
        }
        if name.ends_with("$SingletonList") {
            return Ok("1".into());
        }
        for field in ["size", "mySize", "map.size"] {
            let count = self.read(&format!("{path}.{field}"))?;
            if count != Value::Void {
                return self.display(count);
            }
        }
        Ok(name)
    }

    pub fn weights(&mut self, path: &str) -> Result<String> {
        let value = self.read(path)?;
        let Some(id) = value.object() else {
            return Ok("-".into());
        };
        ensure!(value.tag() == b'[', "Expected weight array");
        let limit = self.vm.array_length(id)?.min(32);
        let mut rendered = vec![];
        for object in self.vm.array_values(id, 0, limit)? {
            let Some(item) = object.object() else {
                rendered.push("-".to_owned());
                continue;
            };
            let mut payload = self.field(object, "name")?;
            if payload == Value::Void {
                payload = self.field(object, "value")?;
            }
            if payload == Value::Void {
                let class = self.class(item)?;
                rendered.push(self.type_name(class)?);
            } else {
                rendered.push(self.display(payload)?);
            }
        }
        Ok(rendered.join(","))
    }
}
