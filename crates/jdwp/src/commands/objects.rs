use crate::{Connection, Value};
use anyhow::{Result, ensure};

impl Connection {
    pub fn object_type(&mut self, object: u64) -> Result<(u8, u64)> {
        let mut r = self.query(9, 1, |w| w.object(object))?;
        Ok((r.byte()?, r.class()?))
    }
    pub fn static_fields(&mut self, class: u64, ids: &[u64]) -> Result<Vec<Value>> {
        self.get_values(class, ids, true)
    }
    pub fn object_fields(&mut self, object: u64, ids: &[u64]) -> Result<Vec<Value>> {
        self.get_values(object, ids, false)
    }
    fn get_values(&mut self, id: u64, ids: &[u64], is_static: bool) -> Result<Vec<Value>> {
        ensure!(ids.len() <= 65536, "Too many fields");
        let mut r = self.query(
            if is_static { 2 } else { 9 },
            if is_static { 6 } else { 2 },
            |w| {
                if is_static {
                    w.class(id)
                } else {
                    w.object(id)
                }
                w.u32(ids.len() as u32);
                for field in ids {
                    w.field(*field);
                }
            },
        )?;
        ensure!(r.count(65536)? == ids.len(), "Inconsistent JVM field count");
        (0..ids.len()).map(|_| r.tagged()).collect()
    }
    pub fn set_field(&mut self, object: u64, field: u64, value: &Value) -> Result<()> {
        self.query(9, 3, |w| {
            w.object(object);
            w.u32(1);
            w.field(field);
            w.value(value, false);
        })?;
        Ok(())
    }
    pub fn set_static_field(&mut self, class: u64, field: u64, value: &Value) -> Result<()> {
        self.query(3, 2, |w| {
            w.class(class);
            w.u32(1);
            w.field(field);
            w.value(value, false);
        })?;
        Ok(())
    }
    pub fn string_value(&mut self, object: u64) -> Result<String> {
        self.query(10, 1, |w| w.object(object))?.string()
    }
    pub fn create_string(&mut self, text: &str) -> Result<Value> {
        ensure!(text.len() <= 1024 * 1024, "Debugger string exceeds 1 MiB");
        let id = self.query(1, 11, |w| w.string(text))?.object()?;
        Ok(Value::Object { tag: b's', id })
    }
    pub fn array_length(&mut self, array: u64) -> Result<u32> {
        self.query(13, 1, |w| w.object(array))?.u32()
    }
    pub fn array_values(&mut self, array: u64, start: u32, length: u32) -> Result<Vec<Value>> {
        ensure!(
            length <= 65536 && start.checked_add(length).is_some(),
            "Invalid array range"
        );
        if length == 0 {
            return Ok(Vec::new());
        }
        let mut r = self.query(13, 2, |w| {
            w.object(array);
            w.u32(start);
            w.u32(length)
        })?;
        let tag = r.byte()?;
        ensure!(r.u32()? == length, "Inconsistent array length");
        // Primitive arrays have one shared tag. Reference arrays additionally
        // carry the runtime tag of every element, including null references.
        (0..length)
            .map(|_| {
                if matches!(tag, b'L' | b'[' | b's' | b't' | b'g' | b'l' | b'c') {
                    r.tagged()
                } else {
                    r.value(tag)
                }
            })
            .collect()
    }
    pub fn new_array(&mut self, ty: u64, length: u32) -> Result<Value> {
        ensure!(length <= 65536, "Debugger array exceeds 65536 elements");
        let value = self
            .query(4, 1, |w| {
                w.class(ty);
                w.u32(length);
            })?
            .tagged()?;
        ensure!(
            value.tag() == b'[' && value.object().is_some(),
            "JVM did not create an array"
        );
        Ok(value)
    }
    pub fn set_array_element(&mut self, array: u64, index: u32, value: &Value) -> Result<()> {
        self.set_array_range(array, index, std::slice::from_ref(value))
    }
    /// Values have no wire tags. The caller must validate the runtime
    /// component type of the destination before writing.
    pub fn set_array_range(&mut self, array: u64, index: u32, values: &[Value]) -> Result<()> {
        ensure!(
            values.len() <= 65536 && index.checked_add(values.len() as u32).is_some(),
            "Invalid array range"
        );
        if values.is_empty() {
            return Ok(());
        }
        self.query(13, 3, |w| {
            w.object(array);
            w.u32(index);
            w.u32(values.len() as u32);
            for v in values {
                w.value(v, false);
            }
        })?;
        Ok(())
    }
}
