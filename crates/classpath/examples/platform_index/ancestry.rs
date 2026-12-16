//! Precompute the reachability of public supertypes in every release.
//! Package-private ancestors are followed, but never added to the output.
use anyhow::{Result, ensure};
use std::{collections::BTreeMap, io::Write};

#[derive(Default)]
struct Class {
    available: u32,
    public: u32,
    parents: BTreeMap<String, u32>,
}

#[derive(Default)]
pub(super) struct Graph(BTreeMap<String, Class>);

pub(super) struct Hierarchy {
    pub bytes: Vec<u8>,
    /// Release masks for non-public types on a public inheritance path.
    pub inherited: BTreeMap<String, u32>,
}

impl Graph {
    pub fn observe(&mut self, name: &str, public: bool, parents: &[&str], releases: u32) {
        let class = self.0.entry(name.to_owned()).or_default();
        class.available |= releases;
        if public {
            class.public |= releases;
        }
        for parent in parents {
            let parent = parent.replace(['/', '$'], ".");
            *class.parents.entry(parent).or_default() |= releases;
        }
    }

    pub fn encode(&self) -> Result<Hierarchy> {
        let mut inherited = BTreeMap::new();
        let index = self
            .0
            .iter()
            .filter(|(_, c)| c.public != 0)
            .enumerate()
            .map(|(id, (name, _))| (name.as_str(), id))
            .collect::<BTreeMap<_, _>>();
        ensure!(index.len() < u16::MAX as usize, "Too many API types");
        let mut output = Vec::new();
        for &name in index.keys() {
            let class = &self.0[name];
            let mut seen = BTreeMap::<&str, u32>::new();
            let mut missing = 0;
            let mut pending = vec![(name, class.public)];
            while let Some((key, versions)) = pending.pop() {
                let entry = seen.entry(key).or_default();
                let fresh = versions & !*entry;
                if fresh == 0 {
                    continue;
                }
                *entry |= fresh;
                if let Some(next) = self.0.get(key) {
                    missing |= fresh & !next.available;
                    for (parent, mask) in &next.parents {
                        let active = fresh & mask;
                        if active != 0 {
                            pending.push((parent, active));
                        }
                    }
                } else {
                    missing |= fresh;
                }
            }
            write!(output, "{name} {:x} {missing:x}", class.public)?;
            for (key, mask) in seen {
                if let Some(base) = self.0.get(key) {
                    let hidden = mask & base.available & !base.public;
                    if hidden != 0 {
                        *inherited.entry(key.to_owned()).or_default() |= hidden;
                    }
                }
                if let Some(id) = index.get(key) {
                    let active = mask & self.0[key].public;
                    if key != name && active != 0 {
                        write!(output, " {id}:{active:x}")?;
                    }
                }
            }
            writeln!(output)?;
        }
        ensure!(output.len() < 2 << 20, "Oversized reference hierarchy");
        Ok(Hierarchy {
            bytes: output,
            inherited,
        })
    }
}
