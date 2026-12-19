//! Matching super declarations for one documentation lookup. Keep the
//! inheritance edges, including classes with no declaration of their own.
//! Documentation locators and hierarchical method signatures walk these
//! edges differently.
use super::{
    Bindings, Resolver, Ty,
    functional::platform,
    signatures::{Signature, raw_bindings},
    types::implicit_java_name,
};
use crate::{
    SymbolId,
    documentation::{DocClass, DocLibrary},
};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java_se::generics;
use rivo_syntax::Kind;
use std::{collections::HashMap, sync::Arc};

const OBJECT: &str = "java.lang.Object";
const LIMIT: usize = 128;

pub(crate) enum Declaration {
    Source(SymbolId),
    Binary(Arc<DocClass>, usize),
}

pub(crate) struct Method {
    pub declaration: Declaration,
    pub is_abstract: bool,
    // The map key for a local declaration uses the empty substitutor.
    // A key projected into the child may have a different erasure.
    separate_key: bool,
    output: Ty,
}

#[derive(Default)]
pub(crate) struct Owner {
    pub name: String,
    pub interface: bool,
    pub method: Option<Method>,
    pub parents: Vec<usize>,
}

pub(crate) struct Hierarchy {
    pub owners: Vec<Owner>,
    pub object: Option<usize>,
}

impl Hierarchy {
    /// The root adds each immediate parent's result independently.
    /// Further up, unrelated declarations are flattened, whereas an
    /// inherited signature merged under its own override stays hidden.
    pub fn displayed(&self, resolver: &Resolver<'_>, release: Option<u16>) -> Vec<usize> {
        let mut visible = Vec::new();
        let mut memo = vec![None; self.owners.len()];
        let mut ancestry = self
            .owners
            .iter()
            .map(|node| node.parents.iter().fold(0u128, |bits, p| bits | 1u128 << p))
            .collect::<Vec<_>>();
        // Transitive closure. One bit per owner, including cyclic input.
        for i in 0..ancestry.len() {
            let inherited = ancestry[i];
            for mask in &mut ancestry {
                if *mask & (1 << i) != 0 {
                    *mask |= inherited;
                }
            }
        }
        let hierarchy = Merging {
            graph: self,
            resolver,
            release,
            ancestry,
        };
        for &parent in &self.owners[0].parents {
            for method in hierarchy.exposed(parent, &mut memo) {
                if !visible.contains(&method) {
                    visible.push(method);
                }
            }
        }
        visible
    }
}

struct Merging<'a, 'db> {
    graph: &'a Hierarchy,
    resolver: &'a Resolver<'db>,
    release: Option<u16>,
    ancestry: Vec<u128>,
}

impl Merging<'_, '_> {
    fn inherits(&self, child: usize, parent: usize) -> bool {
        self.ancestry[child] & (1 << parent) != 0
    }

    fn more_specific(&self, next: &Ty, current: &Ty) -> bool {
        !next.unknown()
            && !current.unknown()
            && !next.primitive()
            && !current.primitive()
            && (next.name != current.name || next.dims != current.dims)
            && self
                .resolver
                .conversion_at(next, current, self.release)
                .is_some()
    }

    // The first method of an erased signature stays the representative
    // until a more specific return or an incompatible default replaces it.
    // Only its *direct* supers from outside its hierarchy are flattened
    // into the next class. Comparing every pair would lose the ordering.
    fn merge(&self, group: &mut Vec<usize>, next: usize) {
        let Some(&first) = group.first() else {
            group.push(next);
            return;
        };
        if group.contains(&next) {
            return;
        }
        let left = &self.graph.owners[first];
        let right = &self.graph.owners[next];
        let (Some(l), Some(r)) = (&left.method, &right.method) else {
            return;
        };
        let default = (left.interface && !l.is_abstract) || (right.interface && !r.is_abstract);
        let dominates = (left.interface || left.name == OBJECT)
            && (!default || !self.inherits(first, next))
            && self.more_specific(&r.output, &l.output);
        if dominates || (default && self.inherits(next, first)) {
            group.clear();
            group.push(next);
            if dominates && !self.inherits(next, first) {
                group.push(first);
            }
        } else if !self.inherits(first, next) {
            group.push(next);
        }
    }

    fn exposed(&self, owner: usize, memo: &mut [Option<Vec<usize>>]) -> Vec<usize> {
        if let Some(old) = &memo[owner] {
            return old.clone();
        }
        memo[owner] = Some(vec![]);
        let node = &self.graph.owners[owner];
        let mut result = Vec::new();
        if let Some(m) = &node.method {
            result.push(owner);
            if !m.separate_key {
                memo[owner] = Some(result.clone());
                return result;
            }
        }
        let mut inherited = Vec::new();
        for &parent in &node.parents {
            for id in self.exposed(parent, memo) {
                self.merge(&mut inherited, id);
            }
        }
        result.extend(inherited);
        memo[owner] = Some(result.clone());
        result
    }
}

fn binary_context(class: &DocClass, ty: &Ty) -> (Bindings, bool, Vec<Ty>) {
    let Some(signature) = class.signature.as_deref().and_then(generics::parse_class) else {
        return (
            Bindings::new(),
            false,
            class.parents.iter().map(Ty::named).collect(),
        );
    };
    let raw = ty.args.is_empty() && !signature.parameters.is_empty();
    let args = if raw {
        raw_bindings(&signature.parameters)
    } else {
        signature
            .parameters
            .iter()
            .map(|p| p.name.clone())
            .zip(ty.args.iter().cloned())
            .collect()
    };
    let parents = signature
        .parents
        .iter()
        .filter_map(|parent| {
            let mut next = platform::signature_type(parent, &args)?;
            if raw {
                next.args.clear();
                next.enclosing = None;
            }
            Some(next)
        })
        .collect();
    (args, raw, parents)
}

impl Resolver<'_> {
    pub(crate) fn documentation_hierarchy(
        &self,
        id: SymbolId,
        owner: SymbolId,
        library: Option<&dyn DocLibrary>,
        budget: &Budget,
    ) -> Result<Hierarchy> {
        let db = self.db;
        let root = self.declaration_type(owner);
        let child = db.symbol(id);
        let actual = self.signature(id, &Bindings::new());
        let erased = self.erased_parameters(id);
        let mut indices = HashMap::from([(root.name.clone(), 0)]);
        let mut queue = vec![root];
        let mut owners = Vec::new();
        let named = db.named(&child.name);
        while owners.len() < queue.len() {
            budget.check()?;
            let pos = owners.len();
            let ty = &queue[pos];
            let mut node = Owner {
                name: ty.name.clone(),
                ..Owner::default()
            };
            let parents = if let Some(base) = self.class(ty) {
                node.interface = matches!(db.symbol(base).kind, Kind::Interface | Kind::Annotation);
                if pos != 0 {
                    let bindings = self.signature_bindings(base, ty);
                    let start = named.partition_point(|s| s.file < base.file);
                    for &method in named[start..].iter().take_while(|s| s.file == base.file) {
                        let s = db.symbol(method);
                        if s.owner != Some(base.local)
                            || s.kind != Kind::Method
                            || s.has_flag("private")
                            || s.has_flag("static")
                            || s.params.len() != child.params.len()
                            || (!node.interface
                                && !s.has_flag("public")
                                && !s.has_flag("protected")
                                && db.unit(base.file).package != db.unit(id.file).package)
                        {
                            continue;
                        }
                        if actual.sub_of(&self.signature(method, &bindings), self) {
                            node.method = Some(Method {
                                declaration: Declaration::Source(method),
                                output: self.signature_type(method, &s.ty, &bindings),
                                is_abstract: s.has_flag("abstract")
                                    || node.interface && !s.has_flag("default"),
                                separate_key: self.erased_parameters(method) != erased,
                            });
                            break;
                        }
                    }
                }
                let mut parents = self.signature_parents(base, ty);
                for parent in &mut parents {
                    if self.class(parent).is_none()
                        && let Some(library) = library
                        && let Some(name) = library.qualify(db.unit(base.file), &parent.name)
                    {
                        parent.name = name;
                    }
                }
                parents
            } else if let Some(library) = library
                && let Some(class) = library.declaration(&ty.name)?
            {
                node.interface = class.interface;
                let (bindings, raw, parents) = binary_context(&class, ty);
                for (index, m) in class.methods.iter().enumerate() {
                    if m.name != child.name
                        || m.flags & (0x0002 | 0x0008) != 0
                        || m.parameters.len() != child.params.len()
                        || m.descriptor.is_empty()
                        || (m.flags & 0x0005 == 0
                            && ty.name.rsplit_once('.').map(|p| p.0)
                                != Some(db.unit(id.file).package.as_str()))
                    {
                        continue;
                    }
                    let Some(declared) =
                        generics::parse_method(m.signature.as_deref().unwrap_or(&m.descriptor))
                    else {
                        continue;
                    };
                    if Signature::from_platform(&declared, &bindings, raw)
                        .is_some_and(|base| actual.sub_of(&base, self))
                    {
                        node.method = Some(Method {
                            declaration: Declaration::Binary(class.clone(), index),
                            output: platform::signature_type(&declared.output, &bindings)
                                .unwrap_or_default(),
                            is_abstract: m.flags & 0x0400 != 0,
                            separate_key: m
                                .parameters
                                .iter()
                                .map(|p| implicit_java_name(p))
                                .ne(erased.iter().map(String::as_str)),
                        });
                        break;
                    }
                }
                parents
            } else {
                Vec::new()
            };
            for mut parent in parents {
                if parent.name == "Object" {
                    parent.name = OBJECT.into();
                }
                if parent.unknown() || parent.name == OBJECT || parent.name == node.name {
                    continue;
                }
                let index = if let Some(&index) = indices.get(&parent.name) {
                    index
                } else {
                    ensure!(queue.len() < LIMIT - 1, "Javadoc supertype limit exceeded");
                    let index = queue.len();
                    indices.insert(parent.name.clone(), index);
                    queue.push(parent);
                    index
                };
                if index != 0 && !node.parents.contains(&index) {
                    node.parents.push(index);
                }
            }
            owners.push(node);
            // Automatic documentation inheritance has a separate Object
            // phase, also for interfaces that declare equals or hashCode.
            if owners.len() == queue.len() && !indices.contains_key(OBJECT) {
                indices.insert(OBJECT.into(), queue.len());
                queue.push(Ty::named(OBJECT));
            }
        }
        let object = indices.get(OBJECT).copied();
        for i in 0..owners.len() {
            let mut parents = std::mem::take(&mut owners[i].parents);
            parents.sort_by_key(|&j| owners[j].interface);
            if !owners[i].interface
                && let Some(object) = object
                && object != i
                && parents.iter().all(|&j| owners[j].interface)
            {
                parents.insert(0, object);
            }
            owners[i].parents = parents;
        }
        Ok(Hierarchy { owners, object })
    }
}
