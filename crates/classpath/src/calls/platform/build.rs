//! Read only class files from the selected SDK, never dependency archives.
//! No class loading or code execution. A bridge maps one erased declaration
//! to the overriding method actually invoked by the compiler's adapter.
mod archives;
mod lambdas;
use super::graph::{Class, Graph, Invocation, Lookup, LookupMode, Method};
use super::words::Words;
use crate::{
    classfile::{code::Instructions, reflection, view},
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
        if let Some((host, simple)) = details.local {
            let pair = (self.words.intern(host)?, self.words.intern(simple)?);
            self.graph.local_classes.insert(owner, pair);
        }
        self.graph.classes.push(Class {
            name: owner,
            inner: details.enclosing_instance,
            constant_predicate: details.constant_predicate,
            shared_predicate: details.shared_predicate,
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
        let mut lambdas = lambdas::Lambdas::default();
        let first_call = self.graph.calls.len();
        let first_lookup = self.graph.lookups.len();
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
            let code = method.code.unwrap_or_default();
            let mut literals = None;
            let mut cleanup = None;
            for (pc, op, index) in Instructions::new(code) {
                if counts.repeated(method.copies.as_ref(), pc, op, index) {
                    continue;
                }
                let (index, special) = match op {
                    0xb6..=0xb9 => (index, op == 0xb7),
                    0xba => {
                        let Some(handle) = details.lambda_method(index) else {
                            continue;
                        };
                        handle
                    }
                    _ => continue,
                };
                let Some((class, member, target)) = details.method(index) else {
                    continue;
                };
                if op == 0xba && class == header.name && member.starts_with("lambda$") {
                    lambdas.link(
                        self.words.intern(member)?,
                        self.words.intern(target)?,
                        caller as u32,
                    );
                    continue;
                }
                if member == "close"
                    && target == "()V"
                    && cleanup
                        .get_or_insert_with(|| {
                            crate::classfile::cleanup::implicit(method, &details)
                        })
                        .binary_search(&pc)
                        .is_ok()
                {
                    continue;
                }
                ensure!(
                    self.graph.calls.len() < 3_000_000,
                    "SDK invocation limit exceeded"
                );
                if op == 0xb6
                    && reflection::is_lookup(class, member, target)
                    && let Some(input) =
                        literals.get_or_insert_with(|| reflection::Literals::read(code))
                    && let Some(lookup) = input.target(pc, header.name, member, &details)
                {
                    ensure!(
                        self.graph.lookups.len() < 65_536,
                        "SDK reflection limit exceeded"
                    );
                    self.graph.lookups.push(Lookup {
                        caller: caller as u32,
                        owner: self.words.intern(&lookup.owner)?,
                        name: self.words.intern(lookup.name)?,
                        signature: lookup
                            .signature
                            .as_deref()
                            .map(|sig| self.words.intern(sig))
                            .transpose()?,
                        mode: match member {
                            "getDeclaredMethod" => LookupMode::Declared,
                            "getMethod" => LookupMode::Public,
                            _ => LookupMode::Handle {
                                is_static: member == "findStatic",
                            },
                        },
                    });
                }
                self.graph.calls.push(Invocation::new(
                    caller as u32,
                    self.words.intern(class)?,
                    self.words.intern(member)?,
                    self.words.intern(target)?,
                    special,
                    method.source_line(pc),
                ));
            }
        }
        lambdas.finish(&mut self.graph, first_call, first_lookup);
        Ok(())
    }
}

pub(super) fn build(roots: &[Root], budget: &Budget) -> Result<Graph> {
    let mut data = Builder::default();
    archives::visit(roots, budget, |id, module, path, bytes| {
        data.add(id, module, path, bytes, budget)
    })?;
    budget.check()?;
    data.graph.finish(data.words);
    budget.check()?;
    Ok(data.graph)
}
