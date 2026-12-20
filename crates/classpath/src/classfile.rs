//! JVMS 4.1–4.6. Read declaration metadata and skip code. This cheap pass
//! avoids decompiling every class when looking up a method name.
pub(crate) mod annotations;
pub(super) mod cleanup;
pub(super) mod code;
pub(super) mod finally;
mod lines;
pub(crate) mod owner;
pub use lines::executable_lines;
pub(super) mod names;
pub(crate) mod nullity;
pub(crate) mod purity;
pub(super) mod reflection;
pub(super) mod view;
use anyhow::{Context, Result, bail, ensure};

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let (s, rest) = self
            .0
            .split_at_checked(len)
            .context("Truncated class file")?;
        self.0 = rest;
        Ok(s)
    }
    fn short(&mut self) -> Result<usize> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()) as usize)
    }
    fn int(&mut self) -> Result<usize> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()) as usize)
    }
}

pub struct Member<'a> {
    pub name: &'a str,
    pub descriptor: &'a str,
    pub signature: Option<&'a str>,
    pub varargs: bool,
    pub exceptions: Vec<&'a str>,
    pub flags: usize,
}

pub fn members(bytes: &[u8]) -> Result<Vec<&str>> {
    let mut names = Vec::new();
    visit(bytes, |member| {
        if !member.name.starts_with('<') {
            names.push(member.name)
        }
    })?;
    Ok(names)
}

pub(super) fn declarations<'a>(
    bytes: &'a [u8],
    accept: impl FnMut(Member<'a>),
) -> Result<Header<'a>> {
    let mut header = Header::default();
    read(bytes, accept, Some(&mut header), false, None, None)?;
    Ok(header)
}

pub fn visit<'a>(bytes: &'a [u8], accept: impl FnMut(Member<'a>)) -> Result<()> {
    read(bytes, accept, None, false, None, None).map(|_| ())
}

#[derive(Default)]
pub(super) struct Header<'a> {
    pub version: rivo_syntax::ClassVersion,
    pub name: &'a str,
    pub flags: usize,
    pub parents: Vec<&'a str>,
    pub source: Option<&'a str>,
    pub signature: Option<&'a str>,
}

impl<'a> Header<'a> {
    /// ClsClassImpl derives a primary filename from the outermost class
    /// only when SourceFile is absent. A present non-Java hint is distinct.
    pub fn source_class(&self) -> Option<String> {
        let stem = match self.source {
            Some(name) => name.strip_suffix(".java")?,
            None => self.name.rsplit('/').next()?.split(['$', '.']).next()?,
        };
        (!stem.is_empty() && stem.len() <= 2048 && !stem.contains(['/', '\\', '.', '\0'])).then(
            || match self.name.rsplit_once('/') {
                Some((package, _)) => format!("{}.{}", package.replace('/', "."), stem),
                None => stem.to_owned(),
            },
        )
    }
}

/// Read stable API facts for the offline release table. Skip annotations
/// marking a preview class, even when its individual members look stable.
#[cfg(feature = "sdk-index-builder")]
pub struct StableApi<'a> {
    pub public: bool,
    pub parents: Vec<&'a str>,
    pub signature: Option<&'a str>,
    pub members: Vec<Member<'a>>,
    pub interface: bool,
}

#[cfg(feature = "sdk-index-builder")]
pub fn stable_api(bytes: &[u8]) -> Result<Option<StableApi<'_>>> {
    let mut header = Header::default();
    let mut facts = vec![];
    let stable = read(
        bytes,
        |m| {
            if m.flags & 0x0005 != 0 {
                facts.push(m);
            }
        },
        Some(&mut header),
        true,
        None,
        None,
    )?;
    Ok(stable.then_some(StableApi {
        public: header.flags & 1 != 0,
        parents: header.parents,
        signature: header.signature,
        members: facts,
        interface: header.flags & 0x0200 != 0,
    }))
}

fn read<'a>(
    bytes: &'a [u8],
    mut accept: impl FnMut(Member<'a>),
    mut header: Option<&mut Header<'a>>,
    stable: bool,
    mut details: Option<&mut view::Details<'a>>,
    mut lines: Option<&mut std::collections::BTreeSet<u16>>,
) -> Result<bool> {
    let mut reader = Reader(bytes);
    ensure!(reader.int()? == 0xcafebabe, "Invalid classfile header");
    let version = reader.take(4)?;
    if let Some(class) = header.as_deref_mut() {
        class.version = rivo_syntax::ClassVersion {
            minor: u16::from_be_bytes([version[0], version[1]]),
            major: u16::from_be_bytes([version[2], version[3]]),
        };
    }
    let count = reader.short()?;
    let mut names = vec![None; count];
    let mut classes = header.as_ref().map(|_| vec![0; count]);
    if let Some(info) = details.as_deref_mut() {
        info.reserve(count);
    }
    let mut cursor = 1;
    while cursor < count {
        let tag = reader.take(1)?[0];
        if let Some(info) = details.as_deref_mut() {
            info.record(cursor, tag, reader.0);
        }
        match tag {
            1 => {
                let size = reader.short()?;
                let raw = reader.take(size)?;
                names[cursor] = std::str::from_utf8(raw).ok();
                if names[cursor].is_none()
                    && let Some(info) = details.as_deref_mut()
                    && info.pass == view::Pass::Declarations
                {
                    info.modified.insert(cursor, raw);
                }
            }
            3 | 4 | 9..=12 | 17 | 18 => {
                reader.take(4)?;
            }
            5 | 6 => {
                reader.take(8)?;
                cursor += 1;
            }
            7 => {
                let name = reader.short()?;
                if let Some(classes) = classes.as_mut() {
                    classes[cursor] = name;
                }
            }
            8 | 16 | 19 | 20 => {
                reader.take(2)?;
            }
            15 => {
                reader.take(3)?;
            }
            tag => bail!("Unsupported constant-pool tag {tag}"),
        }
        cursor += 1;
    }
    if let (Some(out), Some(classes)) = (header.as_mut(), classes.as_ref()) {
        let class = |i: usize| {
            classes
                .get(i)
                .and_then(|n| names.get(*n))
                .copied()
                .flatten()
                .context("Invalid class name index")
        };
        out.flags = reader.short()?;
        out.name = class(reader.short()?)?;
        let parent = reader.short()?;
        if parent != 0 {
            out.parents.push(class(parent)?);
        }
        let interfaces = reader.short()?;
        for _ in 0..interfaces {
            out.parents.push(class(reader.short()?)?);
        }
    } else {
        reader.take(6)?;
        let interfaces = reader.short()?;
        reader.take(interfaces * 2)?;
    }
    let capture = details
        .as_ref()
        .is_some_and(|d| matches!(d.pass, view::Pass::Declarations | view::Pass::Owner));
    for table in 0..2 {
        let len = reader.short()?;
        for _ in 0..len {
            let flags = reader.short()?;
            let name = reader.short()?;
            let descriptor = reader.short()?;
            let attributes = reader.attributes(&names, stable, capture)?;
            if table == 1
                && let Some(lines) = lines.as_deref_mut()
                && let Some(code) = attributes.code
            {
                lines::collect(Reader(code), &names, lines)?;
            }
            let graph = details
                .as_ref()
                .is_some_and(|d| d.pass == view::Pass::Graph);
            let bridge = table == 1
                && flags & 0x0040 != 0
                && details
                    .as_ref()
                    .is_some_and(|d| d.pass == view::Pass::Navigation);
            if graph && table == 0 {
                // javac may omit whole branches guarded by a constant variable.
                if flags & 0x0010 != 0
                    && matches!(names.get(descriptor), Some(Some("Z")))
                    && let Some(index) = attributes.constant
                    && let Some(view) = details.as_mut()
                    && view.boolean(index).is_some()
                {
                    view.constant_predicate = true;
                    view.shared_predicate |= flags & 0x0002 == 0;
                }
                continue;
            }
            if !attributes.preview
                && (graph || bridge || flags & 0x1000 == 0)
                && let Some(Some(value)) = names.get(name)
                && (graph || *value != "<clinit>")
            {
                // JVMS 4.7.5. A name-only scan does not load a class map or
                // allocate exception declarations.
                let mut exceptions = Vec::new();
                if table == 1
                    && !graph
                    && let (Some(data), Some(classes)) = (attributes.exceptions, classes.as_ref())
                {
                    let mut attr = Reader(data);
                    let count = attr.short()?;
                    ensure!(
                        attr.0.len() == count * 2,
                        "Invalid Exceptions attribute length"
                    );
                    for _ in 0..count {
                        let index = attr.short()?;
                        exceptions.push(
                            classes
                                .get(index)
                                .and_then(|&i| names.get(i))
                                .copied()
                                .flatten()
                                .context("Invalid exception class")?,
                        );
                    }
                }
                if let Some(info) = details.as_deref_mut() {
                    info.member(&attributes, &names)?;
                    if !attributes.annotations.is_empty() {
                        info.annotations
                            .insert(Some(info.members.len() - 1), attributes.annotations);
                    }
                }
                accept(Member {
                    exceptions,
                    flags,
                    name: value,
                    signature: attributes.signature,
                    descriptor: names.get(descriptor).copied().flatten().unwrap_or(""),
                    varargs: table == 1 && flags & 0x0080 != 0,
                });
            }
        }
    }
    if let Some(out) = header {
        let attrs = reader.attributes(&names, stable, capture)?;
        out.signature = attrs.signature;
        out.source = attrs.source;
        if let Some(info) = details {
            info.nested(
                out.name,
                attrs.enclosing,
                attrs.nested,
                &names,
                &classes.unwrap_or_default(),
            )?;
            if !attrs.annotations.is_empty() {
                info.annotations.insert(None, attrs.annotations);
            }
            info.is_enum = out.flags & 0x4000 != 0;
            info.names = names;
            if info.pass == view::Pass::Graph
                && let Some(table) = attrs.bootstrap
            {
                info.read_lambdas(Reader(table))?;
            }
        }
        return Ok(!attrs.preview);
    }
    Ok(true)
}
