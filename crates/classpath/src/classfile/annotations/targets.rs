//! JVMS 4.7.16–21. Separate target locations from annotation decoding so
//! inspection and declaration rendering agree on parameter numbering.
use super::{Reader, Record};
use crate::classfile::view::Details;
use anyhow::{Result, bail, ensure};
use rivo_syntax::Kind;

#[derive(Default, Clone, Copy)]
pub(crate) struct Target<'a> {
    pub parameter: Option<u8>,
    /// None denotes a declaration. The empty path is a top-level type use.
    pub path: Option<&'a [u8]>,
}

impl<'a> Details<'a> {
    /// Return the presence of the older, independent Deprecated attribute.
    pub(super) fn visit_annotations(
        &self,
        member: Option<usize>,
        kind: Kind,
        count: usize,
        mut visit: impl FnMut(Target<'a>, &mut Reader<'a>) -> Result<()>,
    ) -> Result<bool> {
        let Some(records) = self.annotations.get(&member) else {
            return Ok(false);
        };
        // Parameter tables may omit synthetic arguments. Never guess the
        // alignment of an inner or enum constructor's source parameters.
        let hidden = kind == Kind::Constructor && (self.enclosing_instance || self.is_enum);
        let mut deprecated = false;
        for record in records {
            match record {
                Record::Deprecated => deprecated = true,
                Record::Declaration(data) => {
                    let mut r = Reader(data);
                    for _ in 0..r.short()? {
                        visit(Target::default(), &mut r)?;
                    }
                    ensure!(r.0.is_empty(), "Invalid declaration annotation length");
                }
                Record::Parameters(data) => {
                    let mut r = Reader(data);
                    let n = r.take(1)?[0];
                    if hidden || n as usize != count {
                        continue;
                    }
                    for i in 0..n {
                        for _ in 0..r.short()? {
                            visit(
                                Target {
                                    parameter: Some(i),
                                    path: None,
                                },
                                &mut r,
                            )?;
                        }
                    }
                    ensure!(r.0.is_empty(), "Invalid parameter annotation length");
                }
                Record::Types(data) => {
                    let mut r = Reader(data);
                    for _ in 0..r.short()? {
                        if let Some(target) = r.type_path(kind, hidden, count)? {
                            visit(target, &mut r)?;
                        } else {
                            r.annotation(0)?;
                        }
                    }
                    ensure!(r.0.is_empty(), "Invalid type annotation length");
                }
            }
        }
        Ok(deprecated)
    }
}

impl<'a> Reader<'a> {
    // Attributes on Code (offsets, catch, and local variables) never enter
    // this reader. Consume but skip bounds, receiver, super and throws types.
    fn type_path(&mut self, kind: Kind, hidden: bool, count: usize) -> Result<Option<Target<'a>>> {
        let target = match self.take(1)?[0] {
            0x00 | 0x01 => {
                self.take(1)?;
                None
            }
            0x10..=0x12 | 0x17 => {
                self.take(2)?;
                None
            }
            0x13 => (kind == Kind::Field).then_some(None),
            0x14 => (kind == Kind::Method).then_some(None),
            0x15 => None,
            0x16 => {
                let index = self.take(1)?[0];
                (!hidden && (index as usize) < count).then_some(Some(index))
            }
            _ => bail!("Invalid declaration type annotation target"),
        };
        let depth = self.take(1)?[0];
        let path = self.take(depth as usize * 2)?;
        Ok(target.map(|parameter| Target {
            parameter,
            path: Some(path),
        }))
    }
}
