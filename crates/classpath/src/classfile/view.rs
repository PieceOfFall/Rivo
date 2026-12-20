//! Extra JVMS attributes requested only for a compiled declaration view.
//! Keep bytecode borrowed and opaque. Never load a class into this process.
mod lambdas;
mod literals;
use super::{
    Header, Member, Reader,
    annotations::{Attributes, Record},
};
use anyhow::{Result, ensure};
use std::collections::BTreeMap;

#[derive(Default, Clone, Copy)]
struct Constant {
    tag: u8,
    first: u16,
    second: u16,
}

/// The graph skips fields. Navigation needs the fields as well as
/// bridge bytecode, but never exposes a synthetic method as a target.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum Pass {
    #[default]
    Declarations,
    Graph,
    Navigation,
    Owner,
}

#[derive(Default)]
pub(crate) struct Details<'a> {
    pub(super) pass: Pass,
    pub(super) is_enum: bool,
    pub(super) modified: BTreeMap<usize, &'a [u8]>,
    pub(super) names: Vec<Option<&'a str>>,
    pool: Vec<Constant>,
    lambda_handles: Vec<Option<u16>>,
    pub(super) annotations: BTreeMap<Option<usize>, Vec<Record<'a>>>,
    pub local: Option<(&'a str, &'a str)>,
    pub enclosing: Option<&'a str>,
    /// A class header cannot encode private and protected. A member
    /// class's own InnerClasses entry carries its Java modifiers.
    pub inner_flags: Option<usize>,
    pub enclosing_instance: bool,
    pub constant_predicate: bool,
    pub shared_predicate: bool,
    pub inner: Vec<(&'a str, usize)>,
    pub members: Vec<Method<'a>>,
}

#[derive(Default)]
pub(crate) struct Method<'a> {
    pub parameters: Vec<Option<&'a str>>,
    pub constant: Option<usize>,
    pub variables: Vec<(usize, &'a str)>,
    pub code: Option<&'a [u8]>,
    pub annotation_default: Option<&'a [u8]>,
    pub(super) handlers: &'a [u8],
    pub copies: Option<super::finally::Copies>,
    lines: Vec<(u16, u16)>,
}

impl<'a> Method<'a> {
    pub fn source_line(&self, pc: u16) -> u16 {
        let end = self.lines.partition_point(|&(start, _)| start <= pc);
        self.lines[..end].last().map_or(0, |&(_, line)| line)
    }

    /// Exception handlers can change the apparent effect of simple code.
    /// Keep inference restricted to handler-free methods.
    pub fn linear_code(&self) -> Option<&'a [u8]> {
        self.code.filter(|_| self.handlers.is_empty())
    }
}

pub(crate) fn parse(bytes: &[u8]) -> Result<(Header<'_>, Vec<Member<'_>>, Details<'_>)> {
    parse_with(bytes, Pass::Declarations)
}

/// The SDK graph needs compiler bridges, but no debug names or source annotations.
pub(crate) fn for_graph(bytes: &[u8]) -> Result<(Header<'_>, Vec<Member<'_>>, Details<'_>)> {
    parse_with(bytes, Pass::Graph)
}

pub(crate) fn for_navigation(bytes: &[u8]) -> Result<(Header<'_>, Vec<Member<'_>>, Details<'_>)> {
    parse_with(bytes, Pass::Navigation)
}

pub(super) fn parse_with(
    bytes: &[u8],
    pass: Pass,
) -> Result<(Header<'_>, Vec<Member<'_>>, Details<'_>)> {
    let mut header = Header::default();
    let mut members = Vec::new();
    let mut details = Details {
        pass,
        ..Default::default()
    };
    super::read(
        bytes,
        |item| members.push(item),
        Some(&mut header),
        false,
        Some(&mut details),
        None,
    )?;
    Ok((header, members, details))
}

impl<'a> Details<'a> {
    pub(super) fn reserve(&mut self, n: usize) {
        self.pool.resize(n, Constant::default());
    }

    pub(super) fn record(&mut self, i: usize, tag: u8, bytes: &[u8]) {
        let short = |start| {
            bytes
                .get(start..start + 2)
                .map_or(0, |s| u16::from_be_bytes([s[0], s[1]]))
        };
        if matches!(self.pass, Pass::Declarations | Pass::Owner)
            && matches!(tag, 5 | 6)
            && i + 1 < self.pool.len()
        {
            self.pool[i + 1] = Constant {
                tag: 0,
                first: short(4),
                second: short(6),
            };
        }
        if self.pass == Pass::Graph && tag == 15 && bytes.len() >= 3 {
            self.pool[i] = Constant {
                tag,
                first: u16::from(bytes[0]),
                second: short(1),
            };
        } else if matches!(tag, 3..=12) || self.pass == Pass::Graph && matches!(tag, 16 | 18) {
            self.pool[i] = Constant {
                tag,
                first: short(0),
                second: short(2),
            };
        }
    }

    pub(super) fn boolean(&self, index: usize) -> Option<bool> {
        let c = self.pool.get(index)?;
        (c.tag == 3 && c.first == 0 && c.second <= 1).then_some(c.second == 1)
    }

    /// Only direct primitive literals. A dynamic constant can have a bootstrap
    /// method and must never be treated as an effect-free numeric load.
    pub(crate) fn numeric(&self, index: u16, wide: bool) -> bool {
        self.pool
            .get(index as usize)
            .is_some_and(|c| matches!((wide, c.tag), (false, 3 | 4) | (true, 5 | 6)))
    }

    pub fn is_string(&self, index: u16) -> bool {
        self.pool.get(index as usize).is_some_and(|c| c.tag == 8)
    }

    pub(super) fn string(&self, index: u16) -> Option<&'a str> {
        let c = self.pool.get(index as usize)?;
        if c.tag != 8 {
            return None;
        }
        self.names.get(c.first as usize).copied().flatten()
    }

    pub fn class(&self, index: u16) -> Option<&'a str> {
        let c = self.pool.get(index as usize)?;
        if c.tag != 7 {
            return None;
        }
        self.names.get(c.first as usize).copied().flatten()
    }

    pub fn method(&self, index: u16) -> Option<(&'a str, &'a str, &'a str)> {
        self.reference(index, 10..=11)
    }

    pub(super) fn field(&self, index: u16) -> Option<(&'a str, &'a str, &'a str)> {
        self.reference(index, 9..=9)
    }

    fn reference(
        &self,
        index: u16,
        tags: std::ops::RangeInclusive<u8>,
    ) -> Option<(&'a str, &'a str, &'a str)> {
        let call = self.pool.get(index as usize)?;
        if !tags.contains(&call.tag) {
            return None;
        }
        let signature = self.pool.get(call.second as usize)?;
        if signature.tag != 12 {
            return None;
        }
        Some((
            self.class(call.first)?,
            self.names
                .get(signature.first as usize)
                .copied()
                .flatten()?,
            self.names
                .get(signature.second as usize)
                .copied()
                .flatten()?,
        ))
    }

    pub fn empty_constructor(&self, index: u16) -> Option<&'a str> {
        let call = self.pool.get(index as usize)?;
        if call.tag != 10 {
            return None;
        }
        let signature = self.pool.get(call.second as usize)?;
        if signature.tag != 12
            || self.names.get(signature.first as usize)? != &Some("<init>")
            || self.names.get(signature.second as usize)? != &Some("()V")
        {
            return None;
        }
        self.class(call.first)
    }

    pub(super) fn nested(
        &mut self,
        owner: &str,
        enclosing: Option<u16>,
        bytes: Option<&'a [u8]>,
        names: &[Option<&'a str>],
        classes: &[usize],
    ) -> Result<()> {
        let Some(mut r) = bytes.map(Reader) else {
            return Ok(());
        };
        let class = |i| {
            classes
                .get(i)
                .and_then(|n| names.get(*n))
                .copied()
                .flatten()
        };
        let count = r.short()?;
        ensure!(r.0.len() == 8 * count, "Invalid InnerClasses length");
        for _ in 0..count {
            let inner = class(r.short()?);
            let outer = class(r.short()?);
            let simple = r.short()?;
            let flags = r.short()?;
            if inner == Some(owner) {
                self.enclosing = outer.or_else(|| enclosing.and_then(|i| class(i as usize)));
                self.inner_flags = outer.map(|_| flags);
            }
            // JVMS 4.7.6–7. A local class has no outer_class_info,
            // but unlike an anonymous one it has a declared simple name.
            if inner == Some(owner)
                && outer.is_none()
                && simple != 0
                && let Some(host) = enclosing.and_then(|i| class(i as usize))
                && let Some(Some(name)) = names.get(simple)
                && !name.is_empty()
                && !name.contains(['/', '.', ';', '['])
            {
                self.local = Some((host, name));
            }
            if inner == Some(owner) && outer.is_some() && flags & 0x0008 == 0 {
                self.enclosing_instance = true;
            }
            if let Some(name) = inner
                && outer == Some(owner)
                && simple != 0
                && flags & 0x1000 == 0
                && name
                    .strip_prefix(owner)
                    .is_some_and(|rest| rest.starts_with('$') && !rest.contains('/'))
            {
                ensure!(self.inner.len() < 2048, "Too many inner classes");
                self.inner.push((name, flags));
            }
        }
        Ok(())
    }

    pub(super) fn member(
        &mut self,
        attributes: &Attributes<'a>,
        names: &[Option<&'a str>],
    ) -> Result<()> {
        let mut method = Method {
            constant: attributes.constant,
            annotation_default: attributes.annotation_default,
            ..Default::default()
        };
        if self.pass == Pass::Declarations
            && let Some(mut r) = attributes.parameters.map(Reader)
        {
            let count = r.take(1)?[0] as usize;
            ensure!(r.0.len() == count * 4, "Invalid MethodParameters length");
            for _ in 0..count {
                let index = r.short()?;
                method.parameters.push(names.get(index).copied().flatten());
                r.short()?;
            }
        }
        if let Some(mut r) = attributes.code.map(Reader) {
            r.take(4)?;
            let len = r.int()?;
            ensure!(len <= 65535, "Invalid JVM code length");
            let bytes = r.take(len)?;
            let handlers = r.short()?;
            method.code = Some(bytes);
            let table = r.take(handlers * 8)?;
            method.handlers = table;
            if self.pass != Pass::Declarations {
                if self.pass == Pass::Graph {
                    method.lines = super::lines::positions(&mut r, names, len)?;
                    if handlers != 0 {
                        method.copies =
                            super::finally::Copies::parse(Reader(table), &method.lines)?;
                    }
                }
                ensure!(self.members.len() < 8192, "Class member limit reached");
                self.members.push(method);
                return Ok(());
            }
            for _ in 0..r.short()? {
                let key = r.short()?;
                let size = r.int()?;
                let mut locals = Reader(r.take(size)?);
                if !matches!(names.get(key), Some(Some("LocalVariableTable"))) {
                    continue;
                }
                let count = locals.short()?;
                ensure!(
                    locals.0.len() == count * 10,
                    "Invalid LocalVariableTable length"
                );
                for _ in 0..count {
                    let start = locals.short()?;
                    locals.short()?;
                    let name = locals.short()?;
                    locals.short()?;
                    let slot = locals.short()?;
                    if start == 0
                        && slot < 256
                        && method.variables.len() < 256
                        && let Some(Some(text)) = names.get(name)
                    {
                        method.variables.push((slot, *text));
                    }
                }
            }
        }
        ensure!(self.members.len() < 8192, "Class member limit reached");
        self.members.push(method);
        Ok(())
    }
}
