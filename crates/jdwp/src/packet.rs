//! JDWP integers are big-endian. IDs have five independent widths negotiated
//! at startup. In particular a frame or a method need not be an object ID.
use crate::{Location, Value};
use anyhow::{Context, Result, bail, ensure};

#[derive(Copy, Clone, Default)]
pub(crate) struct Widths {
    pub field: usize,
    pub method: usize,
    pub object: usize,
    pub class: usize,
    pub frame: usize,
}
impl Widths {
    pub fn read(r: &mut Reader) -> Result<Self> {
        let mut width = || {
            let w = r.u32()? as usize;
            ensure!((1..=8).contains(&w), "Invalid JDWP identifier size {w}");
            Ok::<usize, anyhow::Error>(w)
        };
        Ok(Self {
            field: width()?,
            method: width()?,
            object: width()?,
            class: width()?,
            frame: width()?,
        })
    }
}
pub(crate) struct Writer {
    pub data: Vec<u8>,
    sizes: Widths,
}
impl Writer {
    pub fn new(sizes: Widths) -> Self {
        Self {
            data: Vec::new(),
            sizes,
        }
    }
    pub fn byte(&mut self, v: u8) {
        self.data.push(v)
    }
    pub fn u32(&mut self, v: u32) {
        self.data.extend(v.to_be_bytes())
    }
    pub fn i32(&mut self, v: i32) {
        self.data.extend(v.to_be_bytes())
    }
    pub fn u64(&mut self, v: u64) {
        self.data.extend(v.to_be_bytes())
    }
    pub fn string(&mut self, v: &str) {
        self.u32(v.len() as u32);
        self.data.extend(v.as_bytes())
    }
    fn id(&mut self, n: usize, v: u64) {
        self.data.extend(&v.to_be_bytes()[8 - n..])
    }
    pub fn object(&mut self, v: u64) {
        self.id(self.sizes.object, v)
    }
    pub fn class(&mut self, v: u64) {
        self.id(self.sizes.class, v)
    }
    pub fn method(&mut self, v: u64) {
        self.id(self.sizes.method, v)
    }
    pub fn field(&mut self, v: u64) {
        self.id(self.sizes.field, v)
    }
    pub fn frame(&mut self, v: u64) {
        self.id(self.sizes.frame, v)
    }
    pub fn location(&mut self, loc: Location) {
        self.byte(loc.type_tag);
        self.class(loc.class);
        self.method(loc.method);
        self.u64(loc.offset);
    }
    pub fn value(&mut self, v: &Value, tagged: bool) {
        if tagged {
            self.byte(v.tag());
        }
        match v {
            Value::Void => {}
            Value::Bool(v) => self.byte(u8::from(*v)),
            Value::Byte(v) => self.byte(*v as u8),
            Value::Char(v) => self.data.extend(v.to_be_bytes()),
            Value::Short(v) => self.data.extend(v.to_be_bytes()),
            Value::Int(v) => self.i32(*v),
            Value::Long(v) => self.u64(*v as u64),
            Value::Float(v) => self.u32(v.to_bits()),
            Value::Double(v) => self.u64(v.to_bits()),
            Value::Object { id, .. } => self.object(*id),
        }
    }
}

pub(crate) struct Reader {
    data: Vec<u8>,
    cursor: usize,
    sizes: Widths,
}
impl Reader {
    pub fn new(data: Vec<u8>, sizes: Widths) -> Self {
        Self {
            data,
            cursor: 0,
            sizes,
        }
    }
    fn bytes(&mut self, n: usize) -> Result<&[u8]> {
        let chunk = self.data[self.cursor..]
            .get(..n)
            .context("Truncated JVM response")?;
        self.cursor += n;
        Ok(chunk)
    }
    pub fn byte(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    pub fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    pub fn count(&mut self, maximum: usize) -> Result<usize> {
        let n = self.u32()? as usize;
        ensure!(n <= maximum, "JDWP collection length {n} exceeds {maximum}");
        Ok(n)
    }
    pub fn string(&mut self) -> Result<String> {
        let len = self.count(16 * 1024 * 1024)?;
        let bytes = self.bytes(len)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
    fn id(&mut self, n: usize) -> Result<u64> {
        let mut bytes = [0; 8];
        bytes[8 - n..].copy_from_slice(self.bytes(n)?);
        Ok(u64::from_be_bytes(bytes))
    }
    pub fn object(&mut self) -> Result<u64> {
        self.id(self.sizes.object)
    }
    pub fn class(&mut self) -> Result<u64> {
        self.id(self.sizes.class)
    }
    pub fn method(&mut self) -> Result<u64> {
        self.id(self.sizes.method)
    }
    pub fn field(&mut self) -> Result<u64> {
        self.id(self.sizes.field)
    }
    pub fn frame(&mut self) -> Result<u64> {
        self.id(self.sizes.frame)
    }
    pub fn location(&mut self) -> Result<Location> {
        Ok(Location {
            type_tag: self.byte()?,
            class: self.class()?,
            method: self.method()?,
            offset: self.u64()?,
        })
    }
    pub fn tagged(&mut self) -> Result<Value> {
        let tag = self.byte()?;
        self.value(tag)
    }
    pub fn value(&mut self, tag: u8) -> Result<Value> {
        Ok(match tag {
            b'V' => Value::Void,
            b'Z' => Value::Bool(self.byte()? != 0),
            b'B' => Value::Byte(self.byte()? as i8),
            b'C' => Value::Char(u16::from_be_bytes(self.bytes(2)?.try_into().unwrap())),
            b'S' => Value::Short(i16::from_be_bytes(self.bytes(2)?.try_into().unwrap())),
            b'I' => Value::Int(self.i32()?),
            b'J' => Value::Long(self.u64()? as i64),
            b'F' => Value::Float(f32::from_bits(self.u32()?)),
            b'D' => Value::Double(f64::from_bits(self.u64()?)),
            b'L' | b'[' | b's' | b't' | b'g' | b'l' | b'c' | b'm' => Value::Object {
                tag,
                id: self.object()?,
            },
            _ => bail!("Invalid JVM value tag {tag}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nonuniform_id_sizes_and_primitive_values_roundtrip() -> Result<()> {
        let widths = Widths {
            class: 3,
            method: 6,
            frame: 2,
            field: 4,
            object: 8,
        };
        let mut out = Writer::new(widths);
        let loc = Location {
            type_tag: 1,
            class: 0x132234,
            method: 0xcafe_bad0_0123,
            offset: u64::MAX,
        };
        out.location(loc);
        out.field(42);
        out.frame(1024);
        let values = [
            Value::Int(-1),
            Value::Double(0.25),
            Value::Object {
                tag: b'[',
                id: u64::MAX,
            },
            Value::Short(-20),
            Value::Bool(true),
            Value::Char(20276),
        ];
        for v in &values {
            out.value(v, true)
        }
        let mut input = Reader::new(out.data, widths);
        assert_eq!(input.location()?, loc);
        assert_eq!(input.field()?, 42);
        assert_eq!(input.frame()?, 1024);
        for v in &values {
            assert_eq!(&input.tagged()?, v);
        }
        assert!(input.u32().is_err());
        Ok(())
    }
}
