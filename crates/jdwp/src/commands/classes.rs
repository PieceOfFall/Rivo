use crate::Connection;
use anyhow::Result;

#[derive(Clone, Debug)]
pub struct Class {
    pub type_tag: u8,
    pub id: u64,
    pub signature: String,
    pub status: u32,
}
impl Class {
    pub fn prepared(&self) -> bool {
        self.status & 2 != 0
    }
}
#[derive(Clone, Debug)]
pub struct Member {
    pub id: u64,
    pub name: String,
    pub signature: String,
    pub flags: u32,
}
impl Member {
    pub fn is_static(&self) -> bool {
        self.flags & 8 != 0
    }
}
#[derive(Copy, Clone, Debug)]
pub struct Line {
    pub line: i32,
    pub offset: u64,
}
#[derive(Clone, Debug)]
pub struct Variable {
    pub offset: u64,
    pub name: String,
    pub signature: String,
    pub length: u32,
    pub slot: u32,
}
impl Variable {
    pub fn visible(&self, offset: u64) -> bool {
        offset >= self.offset && offset - self.offset < u64::from(self.length)
    }
}

impl Connection {
    pub fn classes(&mut self) -> Result<Vec<Class>> {
        let mut r = self.query(1, 3, |_| {})?;
        (0..r.count(500_000)?)
            .map(|_| {
                Ok(Class {
                    type_tag: r.byte()?,
                    id: r.class()?,
                    signature: r.string()?,
                    status: r.u32()?,
                })
            })
            .collect()
    }
    pub fn classes_by_signature(&mut self, signature: &str) -> Result<Vec<Class>> {
        let mut r = self.query(1, 2, |w| w.string(signature))?;
        (0..r.count(65536)?)
            .map(|_| {
                Ok(Class {
                    type_tag: r.byte()?,
                    id: r.class()?,
                    signature: signature.to_owned(),
                    status: r.u32()?,
                })
            })
            .collect()
    }
    pub fn signature(&mut self, class: u64) -> Result<String> {
        self.query(2, 1, |w| w.class(class))?.string()
    }
    pub fn superclass(&mut self, class: u64) -> Result<u64> {
        self.query(3, 1, |w| w.class(class))?.class()
    }
    pub fn interfaces(&mut self, class: u64) -> Result<Vec<u64>> {
        let mut r = self.query(2, 10, |w| w.class(class))?;
        (0..r.count(65536)?).map(|_| r.class()).collect()
    }
    pub fn class_loader(&mut self, class: u64) -> Result<u64> {
        self.query(2, 2, |w| w.class(class))?.object()
    }
    pub fn source_file(&mut self, class: u64) -> Result<String> {
        self.query(2, 7, |w| w.class(class))?.string()
    }
    fn members(&mut self, class: u64, methods: bool) -> Result<Vec<Member>> {
        let mut r = self.query(2, if methods { 5 } else { 4 }, |w| w.class(class))?;
        (0..r.count(65536)?)
            .map(|_| {
                let id = if methods { r.method()? } else { r.field()? };
                Ok(Member {
                    id,
                    name: r.string()?,
                    signature: r.string()?,
                    flags: r.u32()?,
                })
            })
            .collect()
    }
    pub fn methods(&mut self, class: u64) -> Result<Vec<Member>> {
        self.members(class, true)
    }
    pub fn fields(&mut self, class: u64) -> Result<Vec<Member>> {
        self.members(class, false)
    }
    pub fn line_table(&mut self, class: u64, method: u64) -> Result<Vec<Line>> {
        let mut r = self.query(6, 1, |w| {
            w.class(class);
            w.method(method)
        })?;
        let (_start, _end) = (r.u64()?, r.u64()?);
        (0..r.count(65536)?)
            .map(|_| {
                Ok(Line {
                    offset: r.u64()?,
                    line: r.i32()?,
                })
            })
            .collect()
    }
    pub fn variables(&mut self, class: u64, method: u64) -> Result<Vec<Variable>> {
        let mut r = self.query(6, 2, |w| {
            w.class(class);
            w.method(method)
        })?;
        let _arg_slots = r.u32()?;
        (0..r.count(65536)?)
            .map(|_| {
                Ok(Variable {
                    offset: r.u64()?,
                    name: r.string()?,
                    signature: r.string()?,
                    length: r.u32()?,
                    slot: r.u32()?,
                })
            })
            .collect()
    }
}
