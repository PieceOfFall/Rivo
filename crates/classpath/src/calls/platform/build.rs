//! Read only class files from the selected SDK, never dependency archives.
//! No class loading or code execution. A bridge maps one erased declaration
//! to the overriding method actually invoked by the compiler's adapter.
use super::graph::{Class, Graph, Invocation, Method, Words};
use crate::{
    archive,
    classfile::{code::Instructions, view},
    roots::Root,
};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use std::collections::HashSet;

#[derive(Default)]
struct Builder {
    loaded: HashSet<u32>,
    words: Words,
    graph: Graph,
    expanded: usize,
}

impl Builder {
    fn add(
        &mut self,
        root: u16,
        module: Option<&str>,
        path: &str,
        bytes: &[u8],
        budget: &Budget,
    ) -> Result<()> {
        let (header, fields, details) = view::for_graph(bytes)?;
        if header.name != path {
            return Ok(());
        }
        let owner = self.words.intern(header.name)?;
        if !self.loaded.insert(owner) {
            return Ok(());
        }
        let parents = header
            .parents
            .into_iter()
            .map(|name| self.words.intern(name))
            .collect::<Result<_>>()?;
        self.graph.classes.push(Class {
            name: owner,
            inner: details.enclosing_instance,
            source: header
                .source
                .and_then(|f| f.strip_suffix(".java"))
                .filter(|s| !s.is_empty() && !s.contains(['.', '/', '\\']))
                .map(|s| self.words.intern(s))
                .transpose()?,
            root,
            module: module.map(|name| self.words.intern(name)).transpose()?,
            flags: header.flags as u16,
            parents,
        });
        ensure!(
            self.graph.classes.len() <= 100_000,
            "SDK call class limit exceeded"
        );
        for (i, (field, method)) in fields.iter().zip(&details.members).enumerate() {
            if i % 128 == 0 {
                budget.check()?;
            }
            if !field.descriptor.starts_with('(') {
                continue;
            }
            let name = self.words.intern(field.name)?;
            let descriptor = self.words.intern(field.descriptor)?;
            if field.flags & 0x0040 != 0 {
                for (_, opcode, index) in Instructions::new(method.code.unwrap_or_default()) {
                    if matches!(opcode, 0xb6..=0xb9)
                        && let Some((target, member, signature)) = details.method(index)
                        && target == header.name
                        && member == field.name
                        && signature != field.descriptor
                    {
                        let actual = self.words.intern(signature)?;
                        self.graph.bridges.insert((owner, name, descriptor), actual);
                        break;
                    }
                }
                continue;
            }
            if field.flags & 0x1000 != 0 && !field.name.starts_with("lambda$") {
                continue;
            }
            let signature = self
                .words
                .intern(field.signature.unwrap_or(field.descriptor))?;
            let caller = self.graph.methods.len();
            ensure!(caller < 850_000, "SDK call method limit exceeded");
            self.graph.methods.push(Method {
                owner,
                name,
                descriptor,
                signature,
                flags: field.flags as u16,
            });
            let mut counts = crate::classfile::finally::Counts::default();
            for (pc, op, index) in Instructions::new(method.code.unwrap_or_default()) {
                if counts.repeated(method.copies.as_ref(), pc, op, index) {
                    continue;
                }
                if !matches!(op, 0xb6..=0xb9) {
                    continue;
                }
                let Some((class, member, target)) = details.method(index) else {
                    continue;
                };
                ensure!(
                    self.graph.calls.len() < 3_000_000,
                    "SDK invocation limit exceeded"
                );
                self.graph.calls.push(Invocation {
                    caller: caller as u32,
                    special: op == 0xb7,
                    owner: self.words.intern(class)?,
                    name: self.words.intern(member)?,
                    descriptor: self.words.intern(target)?,
                });
            }
        }
        Ok(())
    }

    fn read(&mut self, root: &Root, id: u16, budget: &Budget) -> Result<()> {
        let mut archive = archive::load(root, budget)?;
        for i in 0..archive.len() {
            if i % 64 == 0 {
                budget.check()?;
            }
            let name = archive.name(i)?;
            let Some(path) = name.strip_suffix(".class") else {
                continue;
            };
            let (module, path) = if matches!(root.kind, crate::roots::Kind::Image) {
                let Some((module, name)) = path.split_once('/') else {
                    continue;
                };
                (Some(module), name)
            } else {
                (None, path.strip_prefix("classes/").unwrap_or(path))
            };
            if path.starts_with("META-INF/")
                || path.ends_with("module-info")
                || path.ends_with("package-info")
            {
                continue;
            }
            let bytes = archive::read(&mut archive, &name, budget)?;
            self.expanded += bytes.len();
            ensure!(
                self.expanded <= 512 << 20,
                "Expanded SDK bytecode exceeds 512 MiB"
            );
            self.add(id, module, path, &bytes, budget)?;
        }
        Ok(())
    }
}

pub(super) fn build(roots: &[Root], budget: &Budget) -> Result<Graph> {
    let mut data = Builder::default();
    for (id, root) in roots.iter().enumerate() {
        budget.check()?;
        data.read(root, u16::try_from(id)?, budget)?;
    }
    budget.check()?;
    data.graph.finish(data.words);
    budget.check()?;
    Ok(data.graph)
}
