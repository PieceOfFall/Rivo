//! Dense SDK-only postings. Use checked string interning for equality and
//! keep the hash table only during construction. IDs never leave the graph.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Words {
    by_text: HashMap<Box<str>, u32>,
    bytes: usize,
}
impl Words {
    pub fn intern(&mut self, text: &str) -> Result<u32> {
        if let Some(&n) = self.by_text.get(text) {
            return Ok(n);
        }
        let id = self.by_text.len();
        self.bytes += text.len();
        ensure!(
            id < 750_000 && self.bytes <= 32 << 20,
            "SDK call names exceed budget"
        );
        self.by_text.insert(text.into(), id as u32);
        Ok(id as u32)
    }
    pub fn finish(self) -> Vec<Box<str>> {
        let mut out = vec![Box::default(); self.by_text.len()];
        for (text, id) in self.by_text {
            out[id as usize] = text;
        }
        out
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Class {
    pub name: u32,
    pub root: u16,
    pub module: Option<u32>,
    pub source: Option<u32>,
    pub inner: bool,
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
    pub special: bool,
    pub owner: u32,
    pub name: u32,
    pub descriptor: u32,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Graph {
    pub words: Vec<Box<str>>,
    pub classes: Vec<Class>,
    pub methods: Vec<Method>,
    pub calls: Vec<Invocation>,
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
        self.ordered
            .sort_unstable_by_key(|&i| &self.words[i as usize]);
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
        self.declarations
            .sort_unstable_by_key(|&i| self.methods[i as usize].name);
        self.calls.sort_unstable_by_key(|i| i.name);
        self.calls.shrink_to_fit();
    }

    pub(super) fn valid(&self, roots: usize) -> bool {
        let word = |n: u32| (n as usize) < self.words.len();
        let method = |n: u32| (n as usize) < self.methods.len();
        self.words.len() <= 750_000
            && self.classes.len() <= 100_000
            && self.methods.len() <= 850_000
            && self.calls.len() <= 3_000_000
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
            && self
                .calls
                .iter()
                .all(|i| method(i.caller) && word(i.owner) && word(i.name) && word(i.descriptor))
            && self
                .bridges
                .iter()
                .all(|(&(a, b, c), &d)| [a, b, c, d].into_iter().all(word))
    }

    pub fn text(&self, id: u32) -> &str {
        &self.words[id as usize]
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
    pub fn invoking(&self, name: u32) -> &[Invocation] {
        rows(&self.calls, name, |c| c.name)
    }
    pub fn subclasses(&self, name: u32) -> impl Iterator<Item = u32> + '_ {
        rows(&self.heirs, name, |pair| pair.0)
            .iter()
            .map(|pair| pair.1)
    }
}
