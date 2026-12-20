//! Dense SDK-only postings. Use checked string interning for equality and
//! keep the hash table only during construction. IDs never leave the graph.
use super::words::{Names, Words};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize)]
pub(super) struct Class {
    pub name: u32,
    pub root: u16,
    pub module: Option<u32>,
    pub source: Option<u32>,
    pub inner: bool,
    pub constant_predicate: bool,
    pub shared_predicate: bool,
    pub flags: u16,
    pub parents: Box<[u32]>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Method {
    pub owner: u32,
    pub name: u32,
    pub descriptor: u32,
    pub signature: u32,
    pub flags: u16,
}
impl Method {
    pub fn virtual_method(self) -> bool {
        self.flags & (0x0002 | 0x0008 | 0x1000) == 0
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Invocation {
    pub caller: u32,
    pub owner: u32,
    // Two 20-bit word IDs, invokespecial and the original u16 source
    // line share one word. Retain the 16-byte footprint at 3M entries.
    member: u64,
}

impl Invocation {
    const MASK: u64 = (1 << 20) - 1;
    pub fn new(
        caller: u32,
        owner: u32,
        name: u32,
        descriptor: u32,
        special: bool,
        line: u16,
    ) -> Self {
        const { assert!(super::words::MAX_NAMES <= (1 << 20)) };
        Self {
            caller,
            owner,
            member: (u64::from(line) << 41)
                | (u64::from(name) << 21)
                | (u64::from(descriptor) << 1)
                | u64::from(special),
        }
    }
    pub fn special(&self) -> bool {
        self.member & 1 != 0
    }
    pub fn descriptor(&self) -> u32 {
        ((self.member >> 1) & Self::MASK) as u32
    }
    pub fn name(&self) -> u32 {
        ((self.member >> 21) & Self::MASK) as u32
    }
    pub fn line(&self) -> u16 {
        (self.member >> 41) as u16
    }
}

/// A reflective lookup references a declaration without invoking it.
/// Class lookups specify a parameter list, handles a full JVM descriptor.
#[derive(Serialize, Deserialize)]
pub(super) struct Lookup {
    pub caller: u32,
    pub owner: u32,
    pub name: u32,
    pub signature: Option<u32>,
    pub mode: LookupMode,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) enum LookupMode {
    Public,
    Declared,
    Handle { is_static: bool },
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Graph {
    words: Names,
    pub classes: Vec<Class>,
    pub methods: Vec<Method>,
    pub calls: Vec<Invocation>,
    pub lookups: Vec<Lookup>,
    pub local_classes: std::collections::BTreeMap<u32, (u32, u32)>,
    pub bridges: HashMap<(u32, u32, u32), u32>,
    ordered: Vec<u32>,
    declarations: Vec<u32>,
    heirs: Vec<(u32, u32)>,
}

fn rows<T>(items: &[T], name: u32, key: impl Fn(&T) -> u32) -> &[T] {
    let lo = items.partition_point(|a| key(a) < name);
    let hi = items[lo..].partition_point(|a| key(a) == name);
    &items[lo..lo + hi]
}

impl Graph {
    pub fn finish(&mut self, words: Words) {
        self.words = words.finish();
        self.ordered = (0..self.words.len() as u32).collect();
        self.ordered.sort_unstable_by_key(|&i| self.words.text(i));
        self.classes.sort_unstable_by_key(|c| c.name);
        self.classes.shrink_to_fit();
        self.heirs = self
            .classes
            .iter()
            .flat_map(|c| c.parents.iter().map(move |&p| (p, c.name)))
            .collect();
        self.heirs.sort_unstable();
        self.methods.shrink_to_fit();
        self.declarations = (0..self.methods.len() as u32).collect();
        self.declarations.sort_unstable_by_key(|&i| {
            let method = self.methods[i as usize];
            (method.name, method.owner)
        });
        self.calls.sort_unstable_by_key(Invocation::name);
        self.calls.shrink_to_fit();
        self.lookups.sort_unstable_by_key(|i| i.name);
        self.lookups.shrink_to_fit();
    }

    pub(super) fn valid(&self, roots: usize) -> bool {
        let word = |n: u32| (n as usize) < self.words.len();
        let method = |n: u32| (n as usize) < self.methods.len();
        self.words.valid()
            && self.classes.len() <= 100_000
            && self.methods.len() <= 850_000
            && self.calls.len() <= 3_000_000
            && self.lookups.len() <= 65_536
            && self.lookups.iter().all(|i| {
                method(i.caller) && word(i.owner) && word(i.name) && i.signature.is_none_or(word)
            })
            && self.ordered.len() == self.words.len()
            && self.ordered.iter().all(|&i| word(i))
            && self.declarations.len() == self.methods.len()
            && self.declarations.iter().all(|&i| method(i))
            && self.classes.iter().all(|c| {
                word(c.name)
                    && (c.root as usize) < roots
                    && c.module.is_none_or(word)
                    && c.source.is_none_or(word)
                    && c.parents.iter().all(|&p| word(p))
            })
            && self.heirs.iter().all(|&(a, b)| word(a) && word(b))
            && self
                .methods
                .iter()
                .all(|m| word(m.owner) && word(m.name) && word(m.descriptor) && word(m.signature))
            && self.calls.iter().all(|i| {
                method(i.caller)
                    && word(i.owner)
                    && i.member >> 57 == 0
                    && word(i.name())
                    && word(i.descriptor())
            })
            && self.local_classes.len() <= self.classes.len()
            && self
                .local_classes
                .iter()
                .all(|(&id, &(host, simple))| word(id) && word(host) && word(simple))
            && self
                .bridges
                .iter()
                .all(|(&(a, b, c), &d)| [a, b, c, d].into_iter().all(word))
    }

    pub fn has_name(&self, id: u32) -> bool {
        (id as usize) < self.words.len()
    }

    pub fn text(&self, id: u32) -> &str {
        self.words.text(id)
    }
    pub fn id(&self, text: &str) -> Option<u32> {
        self.ordered
            .binary_search_by(|&i| self.text(i).cmp(text))
            .ok()
            .map(|n| self.ordered[n])
    }
    pub fn class(&self, name: u32) -> Option<&Class> {
        self.classes
            .binary_search_by_key(&name, |c| c.name)
            .ok()
            .map(|i| &self.classes[i])
    }
    pub fn methods_named(&self, name: u32) -> &[u32] {
        rows(&self.declarations, name, |&i| self.methods[i as usize].name)
    }
    /// Find overloads without visiting every constructor in the SDK.
    pub fn declared(&self, owner: u32, name: u32) -> &[u32] {
        rows(self.methods_named(name), owner, |&i| {
            self.methods[i as usize].owner
        })
    }
    pub fn invoking(&self, name: u32) -> &[Invocation] {
        rows(&self.calls, name, Invocation::name)
    }
    pub fn looking_up(&self, name: u32) -> &[Lookup] {
        rows(&self.lookups, name, |c| c.name)
    }
    pub fn subclasses(&self, name: u32) -> impl Iterator<Item = u32> + '_ {
        rows(&self.heirs, name, |pair| pair.0)
            .iter()
            .map(|pair| pair.1)
    }
}

#[cfg(test)]
mod tests {
    use super::Invocation;

    #[test]
    fn declarations_are_grouped_by_name_and_owner() {
        use super::{Graph, Method, Words};
        let mut words = Words::default();
        let init = words.intern("<init>").unwrap();
        let other = words.intern("create").unwrap();
        let owner = words.intern("pkg/Base").unwrap();
        let child = words.intern("pkg/Child").unwrap();
        let mut graph = Graph::default();
        for (class, name, descriptor) in [
            (child, init, "(I)V"),
            (owner, init, "()V"),
            (child, other, "()Lpkg/Child;"),
            (child, init, "(Ljava/lang/String;)V"),
        ] {
            let descriptor = words.intern(descriptor).unwrap();
            graph.methods.push(Method {
                owner: class,
                name,
                descriptor,
                signature: descriptor,
                flags: 1,
            });
        }
        graph.finish(words);
        assert_eq!(graph.methods_named(init).len(), 3);
        assert_eq!(graph.declared(owner, init), &[1]);
        assert!(graph.declared(owner, other).is_empty());
        assert_eq!(graph.declared(child, other), &[2]);
        let mut overloaded = graph.declared(child, init).to_vec();
        overloaded.sort_unstable();
        assert_eq!(overloaded, [0, 3]);
    }

    #[test]
    fn three_million_sites_fit_in_48_megabytes() {
        assert!(size_of::<Invocation>() <= 16);
        for descriptor in [0, 1, 127, 128, super::super::words::MAX_NAMES as u32 - 1] {
            for special in [false, true] {
                for line in [0, 1, 2047, 2048, u16::MAX] {
                    let site = Invocation::new(1, 2, 3, descriptor, special, line);
                    let bytes = postcard::to_allocvec(&site).unwrap();
                    let site: Invocation = postcard::from_bytes(&bytes).unwrap();
                    assert_eq!(site.descriptor(), descriptor);
                    assert_eq!(site.special(), special);
                    assert_eq!((site.caller, site.owner, site.name()), (1, 2, 3));
                    assert_eq!(site.line(), line);
                }
            }
        }
    }
}
