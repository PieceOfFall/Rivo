//! Keep display side-effect free. Only read known platform fields. Never
//! run an application's size(), toString() or Throwable.getMessage().
use crate::{
    values::types::WRAPPERS,
    vm::{Vm, type_name},
};
use anyhow::Result;
use rivo_jdwp::Value;

impl Vm {
    fn class_summary(&mut self, id: u64) -> Result<String> {
        // Primitive mirrors have no referenceTypeID. Identify the singleton
        // TYPE fields before asking JDWP to reflect a reference type.
        for (primitive, wrapper) in WRAPPERS {
            if let Some(ty) = self.loaded(wrapper)?
                && ty.prepared()
                && let Some(field) = self
                    .wire
                    .fields(ty.id)?
                    .iter()
                    .find(|f| f.is_static() && f.name == "TYPE")
                && self.wire.static_fields(ty.id, &[field.id])?[0].object() == Some(id)
            {
                return Ok(type_name(primitive));
            }
        }
        let (kind, ty) = self.wire.reflected_type(id)?;
        let name = if kind == 3 {
            self.wire.signature(ty)?.replace('/', ".")
        } else {
            self.class_name(ty)?
        };
        Ok(format!(
            "{} {name}",
            if kind == 2 { "interface" } else { "class" }
        ))
    }
    pub(super) fn object_summary(&mut self, id: u64, class: u64, sig: &str) -> Result<String> {
        if sig == "Ljava/lang/Class;" {
            return Ok(format!("{:?}", self.class_summary(id)?));
        }
        if WRAPPERS.iter().any(|(_, w)| *w == sig)
            && let Some(field) = self.field_binding(Some(id), class, "value")?
            && !matches!(field.value, Value::Object { .. })
        {
            return self.display(field.value);
        }
        if matches!(
            sig,
            "Ljava/util/ArrayList;"
                | "Ljava/util/LinkedList;"
                | "Ljava/util/HashMap;"
                | "Ljava/util/LinkedHashMap;"
                | "Ljava/util/TreeMap;"
        ) && let Some(field) = self.field_binding(Some(id), class, "size")?
            && let Value::Int(size) = field.value
        {
            return Ok(format!(" size = {size}"));
        }
        Ok(String::new())
    }
    pub(super) fn thrown(&mut self, text: &str, id: u64) -> Result<String> {
        let (_, class) = self.wire.object_type(id)?;
        let name = self.class_name(class)?;
        let short = name.rsplit('.').next().unwrap_or(&name);
        let mut detail = String::new();
        if let Some(field) = self.field_binding(Some(id), class, "detailMessage")?
            && let Value::Object {
                tag: b's',
                id: message,
            } = field.value
            && message != 0
        {
            let raw = self.wire.string_value(message)?;
            detail.push_str(": ");
            detail.extend(raw.chars().take(4096));
        }
        Ok(format!(
            "{text} = <error: Method threw '{name}{detail}' exception.> {{{short}@{id}}}"
        ))
    }
}
