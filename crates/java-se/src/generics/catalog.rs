//! Decode generic declarations on demand. Stored zip entries share the
//! existing platform cache and idle eviction policy.
use super::{Parameter, Signature, Type, parse_class, parse_method};
use crate::{
    COMMON,
    descriptor::ArgumentCounts,
    table::{Archive, Signatures},
};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    ops::Range,
    sync::{Arc, LazyLock, OnceLock},
    time::{Duration, Instant},
};

pub struct Class {
    public: bool,
    pub interface: bool,
    pub parameters: Vec<Parameter>,
    pub parents: Vec<Type>,
    pub declarations: Vec<Method>,
    protected: Vec<Method>,
    fields: Vec<Field>,
}

struct Field {
    name: Box<str>,
    is_static: bool,
    signature: Box<str>,
}

pub struct Method {
    pub name: Box<str>,
    pub is_static: bool,
    pub is_abstract: bool,
    pub varargs: bool,
    text: Box<str>,
    signature: OnceLock<Option<Signature>>,
}

impl Method {
    /// Erased exception classes in JVM declaration order.
    pub fn exceptions(&self) -> impl Iterator<Item = &str> {
        self.text.split_ascii_whitespace().skip(1)
    }

    pub fn signature(&self) -> Option<&Signature> {
        self.signature
            .get_or_init(|| parse_method(self.text.split_ascii_whitespace().next()?))
            .as_ref()
    }
}

impl Class {
    /// True for a static field, false for an instance field, None when
    /// this release has no public declaration on the class itself.
    pub fn field_is_static(&self, name: &str) -> Option<bool> {
        self.fields
            .iter()
            .find(|field| field.name.as_ref() == name)
            .map(|field| field.is_static)
    }

    /// Parse only the selected field. The enclosing class and unrelated
    /// fields can be used without expanding any field signatures.
    pub fn field_type(&self, name: &str) -> Option<Type> {
        let field = self.fields.iter().find(|f| f.name.as_ref() == name)?;
        super::parse::field_type(&field.signature)
    }

    pub fn methods<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Method> {
        self.declarations
            .iter()
            .filter(move |m| m.name.as_ref() == name)
    }

    /// Additional protected declarations are available only when walking
    /// super signatures. Never expose them to public API or overload queries.
    pub fn super_methods<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Method> {
        self.methods(name).chain(
            self.protected
                .iter()
                .filter(move |m| m.name.as_ref() == name),
        )
    }

    fn read(lines: &str, release: u16) -> Option<Self> {
        let mut declarations = Vec::new();
        let mut protected = Vec::new();
        let mut fields = Vec::new();
        let mut header = None;
        for line in lines.lines() {
            let (mask, line) = line.split_once(' ')?;
            if u32::from_str_radix(mask, 16).ok()? & (1 << release) == 0 {
                continue;
            }
            let (kind, rest) = line.split_once(' ')?;
            if kind == "F" {
                let (flags, rest) = rest.split_once(' ')?;
                let (name, signature) = rest.split_once(' ')?;
                fields.push(Field {
                    name: name.into(),
                    is_static: u32::from_str_radix(flags, 16).ok()? & 8 != 0,
                    signature: signature.into(),
                });
            } else if matches!(kind, "M" | "P") {
                let (flags, rest) = rest.split_once(' ')?;
                let (name, text) = rest.split_once(' ')?;
                let flags = u32::from_str_radix(flags, 16).ok()?;
                let methods = if kind == "P" {
                    &mut protected
                } else {
                    &mut declarations
                };
                methods.push(Method {
                    name: name.into(),
                    is_static: flags & 8 != 0,
                    is_abstract: flags & 0x400 != 0,
                    varargs: flags & 0x80 != 0,
                    text: text.into(),
                    signature: OnceLock::new(),
                });
            } else if matches!(kind, "C" | "I" | "c" | "i") && header.is_none() {
                let (parameters, parents) = if rest.is_empty() {
                    (Vec::new(), Vec::new())
                } else {
                    let shape = parse_class(rest)?;
                    (shape.parameters, shape.parents)
                };
                header = Some((
                    matches!(kind, "C" | "I"),
                    matches!(kind, "I" | "i"),
                    parameters,
                    parents,
                ));
            } else {
                return None;
            }
        }
        let (public, interface, parameters, parents) = header?;
        Some(Self {
            public,
            interface,
            parameters,
            parents,
            declarations,
            protected,
            fields,
        })
    }
}

struct Shard {
    text: String,
    offsets: HashMap<Box<str>, Range<usize>>,
}

impl Shard {
    fn read(archive: &mut Archive, key: u8) -> Option<Self> {
        let file = archive.by_name(&format!("types/{key:02}.txt")).ok()?;
        let mut text = String::new();
        file.take(1 << 20).read_to_string(&mut text).ok()?;
        if !text.ends_with("\n\n") || text.len() >= 1 << 20 {
            return None;
        }
        let mut offsets = HashMap::new();
        let mut pos = 0;
        for block in text.split_terminator("\n\n") {
            let (class, body) = block.split_once('\n')?;
            let end = pos + block.len();
            offsets.insert(class.into(), end - body.len()..end);
            pos = end + 2;
        }
        Some(Self { text, offsets })
    }
}

impl crate::Platform {
    /// Upper bound on candidate method names for a small set of declaring
    /// classes across all supported Java releases. This is a negative filter:
    /// callers still have to resolve the release, receiver and overload.
    /// A missing class or invalid table disables the optimization.
    pub fn declared_method_names(owners: &[&str]) -> Option<HashSet<Box<str>>> {
        if owners.len() > 128 || owners.iter().any(|s| s.len() > 2048) {
            return None;
        }
        let mut groups = HashMap::<u8, Vec<&str>>::new();
        for &name in owners {
            let key = blake3::hash(name.as_bytes()).as_bytes()[0] % 64;
            groups.entry(key).or_default().push(name);
        }
        let mut data = Signatures::load().ok()?;
        let mut names = HashSet::new();
        for (key, types) in groups {
            let shard = Shard::read(&mut data.archive, key)?;
            for owner in types {
                for line in shard.text[shard.offsets.get(owner)?.clone()].lines() {
                    let mut fields = line.split_ascii_whitespace();
                    let _versions = fields.next()?;
                    if fields.next()? == "M" {
                        let _flags = fields.next()?;
                        let method = fields.next()?;
                        if method != "<init>" && !names.contains(method) {
                            names.insert(Box::<str>::from(method));
                        }
                    }
                }
            }
        }
        Some(names)
    }
}

#[derive(Default)]
pub(crate) struct Catalog {
    shards: HashMap<u8, Shard>,
    classes: HashMap<u16, HashMap<Box<str>, Arc<Class>>>,
    weight: usize,
}

impl Catalog {
    fn lookup(&mut self, archive: &mut Archive, name: &str, release: u16) -> Option<Arc<Class>> {
        if let Some(c) = self.classes.get(&release).and_then(|cache| cache.get(name)) {
            return Some(c.clone());
        }
        let key = blake3::hash(name.as_bytes()).as_bytes()[0] % 64;
        let shard = match self.shards.entry(key) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(Shard::read(archive, key)?),
        };
        let range = shard.offsets.get(name)?;
        let class = Arc::new(Class::read(&shard.text[range.clone()], release)?);
        if self.weight >= 8192 {
            self.classes.clear();
            self.weight = 0;
        }
        self.weight += class.declarations.len() + class.protected.len() + class.fields.len() + 4;
        self.classes
            .entry(release)
            .or_default()
            .insert(name.into(), class.clone());
        Some(class)
    }
}

// Most calls have no checked exceptions. Avoid loading their library
// classes just to prove the absence of a throws clause.
static THROWING_NAMES: LazyLock<Option<HashMap<Box<str>, ArgumentCounts>>> = LazyLock::new(|| {
    let mut signatures = Signatures::load().ok()?;
    let mut names = String::new();
    signatures
        .archive
        .by_name("throws.txt")
        .ok()?
        .take(1 << 20)
        .read_to_string(&mut names)
        .ok()?;
    if names.is_empty() || !names.ends_with('\n') || names.len() >= 1 << 20 {
        return None;
    }
    names
        .lines()
        .map(|row| {
            let (name, mask) = row.split_once(' ')?;
            Some((
                name.into(),
                ArgumentCounts(u64::from_str_radix(mask, 16).ok()?),
            ))
        })
        .collect()
});

/// Constructors use the simple class name. An absent or broken index
/// always falls back to resolving the call against the selected release.
pub fn may_throw(name: &str) -> bool {
    THROWING_NAMES
        .as_ref()
        .is_none_or(|names| names.contains_key(name))
}

/// A positive answer is only a candidate. It may involve another overload,
/// another class with the same method name or a different release.
pub fn may_throw_with_arity(name: &str, arity: usize) -> bool {
    THROWING_NAMES
        .as_ref()
        .is_none_or(|names| names.get(name).is_some_and(|counts| counts.contains(arity)))
}

/// Look up a public declaration at one release. An unspecified release
/// selects the latest known shapes for source inference only.
pub fn class(name: &str, release: Option<u16>) -> Option<Arc<Class>> {
    class_for_inheritance(name, release).filter(|c| c.public)
}

/// Follow an existing superclass or interface edge. Never use these
/// records to resolve a top-level name or enumerate accessible types.
pub fn class_for_inheritance(name: &str, release: Option<u16>) -> Option<Arc<Class>> {
    let release = release.unwrap_or(25);
    if !(8..=25).contains(&release) || !(name.starts_with("java.") || name.starts_with("javax.")) {
        return None;
    }
    let mut cache = COMMON.cache.try_lock_for(Duration::from_secs(1))?;
    if cache.is_none() {
        *cache = Some((Instant::now(), Signatures::load().ok()?));
    }
    let (time, table) = cache.as_mut()?;
    *time = Instant::now();
    table.generics.lookup(&mut table.archive, name, release)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_record_round_trips_with_the_bounded_parser() {
        let mut data = Signatures::load().unwrap();
        let mut classes = 0;
        let mut ancestors = 0;
        let mut inherited_fields = 0;
        let mut methods = 0;
        let mut protected = 0;
        let mut fields = 0;
        let mut static_fields = 0;
        let mut unique_fields = HashSet::new();
        for key in 0..64 {
            let file = Shard::read(&mut data.archive, key).unwrap();
            for (name, range) in file.offsets {
                let block = &file.text[range];
                ancestors += usize::from(
                    block
                        .lines()
                        .any(|l| matches!(l.split_ascii_whitespace().nth(1), Some("c" | "i"))),
                );
                classes += usize::from(
                    block
                        .lines()
                        .any(|l| matches!(l.split_ascii_whitespace().nth(1), Some("C" | "I"))),
                );
                let mut releases = HashMap::new();
                for line in block.lines() {
                    let (mask, line) = line.split_once(' ').unwrap();
                    let (kind, text) = line.split_once(' ').unwrap();
                    if kind == "M" {
                        let mut parts = text.split_ascii_whitespace();
                        let flags = u32::from_str_radix(parts.next().unwrap(), 16).unwrap();
                        let method = parts.next().unwrap();
                        let signature = parts.next().unwrap();
                        let parsed = parse_method(signature).expect("bounded member signature");
                        if parts.next().is_some() {
                            let spelling = if method == "<init>" {
                                name.rsplit('.').next().unwrap()
                            } else {
                                method
                            };
                            let arity = parsed.inputs.len();
                            assert!(may_throw_with_arity(spelling, arity), "{name} {text}");
                            if flags & 0x80 != 0 {
                                assert!(may_throw_with_arity(spelling, arity - 1), "{name} {text}");
                                assert!(
                                    may_throw_with_arity(spelling, arity + 80),
                                    "{name} {text}"
                                );
                            }
                        }
                        methods += 1;
                    } else if kind == "P" {
                        let mut parts = text.split_ascii_whitespace();
                        let _flags = u32::from_str_radix(parts.next().unwrap(), 16).unwrap();
                        let method = parts.next().unwrap();
                        assert_ne!(method, "<init>");
                        let signature = parts.next().unwrap();
                        parse_method(signature).expect("bounded protected method signature");
                        let release =
                            u32::from_str_radix(mask, 16).unwrap().trailing_zeros() as u16;
                        let class = releases
                            .entry(release)
                            .or_insert_with(|| Class::read(block, release).unwrap());
                        assert!(
                            class.protected.iter().any(|m| m.name.as_ref() == method
                                && m.text.split_ascii_whitespace().next() == Some(signature)),
                            "{name} {text}"
                        );
                        protected += 1;
                    } else if kind == "F" {
                        let (bits, rest) = text.split_once(' ').unwrap();
                        let (field, signature) = rest.split_once(' ').unwrap();
                        assert!(matches!(bits, "0" | "8"), "{name} {text}");
                        assert!(!field.is_empty() && !field.contains(' '), "{name} {text}");
                        let mask = u32::from_str_radix(mask, 16).unwrap();
                        let release = mask.trailing_zeros() as u16;
                        assert!((8..=25).contains(&release), "{name} {text}");
                        let class = releases
                            .entry(release)
                            .or_insert_with(|| Class::read(block, release).unwrap());
                        assert_eq!(
                            class.field_is_static(field),
                            Some(bits == "8"),
                            "{name} {field}"
                        );
                        let actual = class.field_type(field).unwrap();
                        assert_eq!(Some(actual), super::super::parse::field_type(signature));
                        if class.public {
                            unique_fields.insert((name.clone(), field.to_owned(), bits == "8"));
                            fields += 1;
                            static_fields += usize::from(bits == "8");
                        } else {
                            inherited_fields += 1;
                        }
                    } else {
                        assert!(matches!(kind, "C" | "I" | "c" | "i"), "{name} {text}");
                        if !text.is_empty() {
                            assert!(parse_class(text).is_some(), "{name} {text}");
                        }
                    }
                }
            }
        }
        assert_eq!(classes, 4486);
        assert!(methods > 30_000);
        assert_eq!(protected, 2771);
        assert_eq!((ancestors, inherited_fields), (11, 40));
        assert_eq!((fields, static_fields), (6615, 6402));
        assert_eq!(unique_fields.len(), 6613);
        assert_eq!(unique_fields.iter().filter(|f| f.2).count(), 6400);
        println!("{classes} classes with {methods} public method records");
    }
}
