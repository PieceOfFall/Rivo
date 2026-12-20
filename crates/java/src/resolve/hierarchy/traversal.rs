//! Only project and declaration nodes are represented by SymbolId. External
//! methods have query-local keys and can never reach source modification APIs.
use super::{CallNode, CallOptions};
use crate::{Direction, Resolver, Snapshot, SymbolId};
use anyhow::{Context, Result, ensure};
use rivo_core::Budget;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallKey {
    Symbol(SymbolId),
    /// A light PSI method has no body or indexed symbol of its own.
    RecordAccessor(SymbolId, u32),
    External(u32),
}

pub struct ExternalCall {
    pub key: u32,
    pub signature: String,
    pub file_path: String,
    pub usages: usize,
}

/// Implemented by a classpath adapter. Both filtering and merging happen
/// before resolving a path or taking a page, including on repeated requests.
pub trait CallProvider {
    /// Matched source callers share their compiled declaration's identity,
    /// including for recursion checks and subsequent project references.
    fn external_key(&self, key: u32) -> CallKey {
        CallKey::External(key)
    }
    /// Resolve a declaration's navigation element after binding and paging.
    /// This does not replace the symbol used to traverse the hierarchy.
    fn navigation_path(&mut self, _db: &Snapshot, _id: SymbolId) -> Result<Option<String>> {
        Ok(None)
    }
    fn visible(&mut self, _db: &Snapshot, _a: SymbolId, _b: SymbolId) -> Result<bool> {
        Ok(true)
    }
    fn related(
        &mut self,
        _db: &Snapshot,
        _id: CallKey,
        _direction: Direction,
    ) -> Result<Vec<ExternalCall>> {
        Ok(vec![])
    }
}

impl CallProvider for () {}

struct Step {
    key: CallKey,
    signature: String,
    usages: usize,
    external_path: Option<String>,
}

impl Step {
    fn symbol(db: &Snapshot, id: SymbolId, usages: usize, strict: bool) -> Self {
        Self {
            key: CallKey::Symbol(id),
            signature: db.tree_signature(id, strict),
            usages,
            external_path: None,
        }
    }
    fn order(&self) -> (&str, &str) {
        (super::display_name(&self.signature), &self.signature)
    }
}

impl Snapshot {
    fn incoming_signature(&self, caller: SymbolId, target: SymbolId) -> String {
        // A call in a class initializer has no enclosing constructor.
        if self.symbol(caller).kind.is_type()
            && matches!(
                self.symbol(target).kind,
                rivo_syntax::Kind::Method | rivo_syntax::Kind::Field | rivo_syntax::Kind::Constant
            )
        {
            self.initializer_signature(caller)
        } else {
            self.tree_signature(caller, true)
        }
    }
}

impl Resolver<'_> {
    /// Incoming edges in an isolated, read-only source attachment. A
    /// contract search excludes calls through sibling implementations.
    pub fn library_callers(
        &mut self,
        target: SymbolId,
        contract: bool,
        budget: &Budget,
    ) -> Result<Vec<(SymbolId, String, usize)>> {
        let edges = if contract {
            let owner = self.db.owner_type(target);
            self.call_sites(target, Direction::Incoming, true, budget)?
                .into_iter()
                .filter_map(|(id, sites)| {
                    let count = sites
                        .into_iter()
                        .filter(|&at| {
                            let reference = self.db.reference(at);
                            if self.without_qualifier_expression(at) {
                                return true;
                            }
                            let receiver = self.receiver(at.file, reference);
                            !reference.receiver.is_super()
                                && owner.is_some()
                                && self.class(&receiver) == owner
                        })
                        .count();
                    (count > 0).then_some((id, count))
                })
                .collect()
        } else {
            self.edges(
                target,
                Direction::Incoming,
                true,
                &mut BTreeMap::new(),
                budget,
            )?
        };
        Ok(edges
            .into_iter()
            .map(|(id, count)| (id, self.db.incoming_signature(id, target), count))
            .collect())
    }

    pub fn hierarchy(
        &mut self,
        root: SymbolId,
        direction: Direction,
        options: &CallOptions,
        budget: &Budget,
    ) -> Result<CallNode> {
        self.hierarchy_with(root, direction, options, budget, &mut ())
    }

    pub fn hierarchy_with(
        &mut self,
        root: SymbolId,
        direction: Direction,
        options: &CallOptions,
        budget: &Budget,
        provider: &mut dyn CallProvider,
    ) -> Result<CallNode> {
        ensure!(
            options.depth <= 32
                && options.tree_path.len() <= 64
                && (1..=10_000).contains(&options.max_nodes)
                && (1..=1000).contains(&options.max_children),
            "Use depth 0..32, up to 64 path segments, maxNodes 1..10000 and maxChildren 1..1000"
        );
        let mut target = Step::symbol(self.db, root, 1, options.idea_compat);
        let mut builder = Builder {
            resolver: self,
            provider,
            options,
            budget,
            direction,
            ancestors: vec![],
            path: vec![],
            remaining: options.max_nodes,
            bytes: 0,
        };
        for part in &options.tree_path {
            let child = builder.branches(target.key)?
                .into_iter()
                .find(|child| child.signature == *part)
                .with_context(|| {
                    let prefix = serde_json::to_string(&builder.path).unwrap_or_default();
                    format!("treePath component not found under {prefix}. Copy treePath values exactly from a previous analyze_calls result.")
                })?;
            builder.ancestors.push(target.key);
            builder.path.push(part.clone());
            target = child;
        }
        builder.node(target, options.depth, options.child_offset)
    }
}

struct Builder<'a, 'db> {
    resolver: &'a mut Resolver<'db>,
    provider: &'a mut dyn CallProvider,
    options: &'a CallOptions,
    budget: &'a Budget,
    direction: Direction,
    ancestors: Vec<CallKey>,
    path: Vec<String>,
    remaining: usize,
    bytes: usize,
}

impl Builder<'_, '_> {
    fn branches(&mut self, key: CallKey) -> Result<Vec<Step>> {
        self.budget.check()?;
        let strict = self.options.idea_compat;
        // Incoming nodes terminate on cycles. Outgoing traversal shows
        // other children, excluding edges to earlier ancestors.
        if strict && self.direction == Direction::Incoming && self.ancestors.contains(&key) {
            return Ok(vec![]);
        }
        let db = self.resolver.db;
        let mut steps = Vec::new();
        if matches!(key, CallKey::RecordAccessor(_, _)) {
            return Ok(steps);
        }
        if let CallKey::Symbol(id) = key {
            let mut accessors = BTreeMap::new();
            for (child, sites) in
                self.resolver
                    .edges(id, self.direction, strict, &mut accessors, self.budget)?
            {
                if self.provider.visible(db, id, child)? {
                    steps.push(if strict && self.direction == Direction::Incoming {
                        Step {
                            key: CallKey::Symbol(child),
                            signature: db.incoming_signature(child, id),
                            usages: sites,
                            external_path: None,
                        }
                    } else {
                        Step::symbol(db, child, sites, strict)
                    });
                }
            }
            for ((record, index), usages) in accessors {
                if self.provider.visible(db, id, record)? {
                    let param = &db.symbol(record).params[index as usize];
                    steps.push(Step {
                        key: CallKey::RecordAccessor(record, index),
                        signature: format!("{}()", param.name),
                        external_path: None,
                        usages,
                    });
                }
            }
        }
        if strict {
            let external = self.provider.related(db, key, self.direction)?;
            if !external.is_empty() {
                // An attached source may navigate to a declaration that
                // has already contributed through the binary snapshot.
                let seen: HashSet<_> = steps.iter().map(|step| step.key).collect();
                for call in external {
                    let key = self.provider.external_key(call.key);
                    if !seen.contains(&key) {
                        steps.push(Step {
                            key,
                            signature: call.signature,
                            usages: call.usages,
                            external_path: Some(call.file_path),
                        });
                    }
                }
            }
            if self.direction == Direction::Outgoing {
                steps.retain(|child| !self.ancestors.contains(&child.key));
            }
        }
        steps.sort_by(|a, b| a.order().cmp(&b.order()));
        if strict {
            // IDEA accumulates by the complete displayed signature after
            // name resolution, regardless of file or declaration kind.
            // Stable sorting keeps the first node available for expansion.
            steps.dedup_by(|next, first| {
                if next.signature == first.signature {
                    first.usages += next.usages;
                    true
                } else {
                    false
                }
            });
        }
        Ok(steps)
    }

    fn node(&mut self, step: Step, depth: usize, offset: usize) -> Result<CallNode> {
        self.budget.check()?;
        self.remaining -= 1;
        let db = self.resolver.db;
        let (mut file_path, line) = match step.key {
            CallKey::Symbol(id) => (db.path(id.file).to_owned(), db.symbol(id).at.line),
            CallKey::RecordAccessor(record, index) => (
                db.path(record.file).to_owned(),
                db.symbol(record).params[index as usize].at.line,
            ),
            CallKey::External(_) => (step.external_path.context("Missing library location")?, 0),
        };
        if self.options.idea_compat {
            if let CallKey::Symbol(id) | CallKey::RecordAccessor(id, _) = step.key
                && let Some(path) = self.provider.navigation_path(db, id)?
            {
                file_path = path;
            }
            outer_file(&mut file_path);
        }
        self.bytes += self.path.iter().map(String::len).sum::<usize>()
            + step.signature.len()
            + file_path.len()
            + 100;
        ensure!(
            self.bytes <= 8 * 1024 * 1024,
            "Call hierarchy exceeds 8 MiB. Lower depth or maxNodes"
        );
        let mut result = CallNode {
            symbol: step.signature,
            file_path,
            line,
            usages: step.usages,
            tree_path: self.path.clone(),
            total_children: None,
            child_offset: offset,
            children: vec![],
            recursive: self.ancestors.contains(&step.key),
        };
        if depth == 0 || (!self.options.idea_compat && result.recursive) {
            return Ok(result);
        }
        let children = self.branches(step.key)?;
        self.ancestors.push(step.key);
        result.total_children = Some(children.len());
        for child in children
            .into_iter()
            .skip(offset)
            .take(self.options.max_children)
        {
            if self.remaining == 0 {
                break;
            }
            self.path.push(child.signature.clone());
            result.children.push(self.node(child, depth - 1, 0)?);
            self.path.pop();
        }
        self.ancestors.pop();
        Ok(result)
    }
}

// A nested JVM class has a distinct binary identity, but IDEA opens its
// decompiled declaration in the outer class's virtual file.
fn outer_file(path: &mut String) {
    if path.ends_with(".class")
        && let Some((_, entry)) = path.rsplit_once("!/")
        && let Some((outer, _)) = entry
            .rsplit('/')
            .next()
            .and_then(|name| name.split_once('$'))
        && !outer.is_empty()
        && let Some((dir, _)) = path.rsplit_once('/')
    {
        *path = format!("{dir}/{outer}.class");
    }
}
