//! For an override outside the SDK, the JVM member reference gives a
//! candidate declaration. The expression type in the Java file determines
//! which references can reach that override. Only SDK facts are cached.
mod facts;
mod origin;
use super::super::graph::{Graph, Method};
use super::{HashMap, HashSet, Session};
use anyhow::{Result, ensure};
pub(super) use facts::Facts;
use rivo_core::{Budget, Project};
use rivo_java::{CallQualifier, Resolver, Snapshot, SymbolId};
use rivo_java_se::descriptor;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Site {
    receiver: u32,
    first_signature: u32,
}

struct Scope<'a> {
    graph: &'a Graph,
    views: HashMap<u32, Vec<String>>,
    roots: HashSet<u32>,
}

impl Scope<'_> {
    fn owner(&self, name: &str) -> Option<u32> {
        self.graph.owner_id(name.to_owned()).or_else(|| {
            (!name.contains('.')).then(|| self.graph.owner_id(format!("java.lang.{name}")))?
        })
    }

    fn accepts_class(&self, site: Site, args: &[String]) -> bool {
        self.views.get(&site.receiver).is_some_and(|view| {
            view.is_empty()
                || args.is_empty()
                || view == args
                || self.roots.contains(&site.first_signature)
        })
    }

    fn usages(
        &self,
        sites: &[Site],
        expressions: &[(usize, CallQualifier)],
        arity: usize,
    ) -> usize {
        let eligible = || {
            expressions
                .iter()
                .filter(|(n, _)| *n == arity || *n == usize::MAX)
        };
        if eligible().next().is_none() {
            return sites
                .iter()
                .filter(|s| self.views.contains_key(&s.receiver))
                .count();
        }
        // JVM invocation order and source order need not agree. In
        // particular, a single method may invoke inherited Object methods
        // on unrelated types. Count known receivers as a multiset.
        let mut remaining = BTreeMap::new();
        for &site in sites {
            remaining.entry(site.receiver).or_insert((site, 0usize)).1 += 1;
        }
        let mut total = 0;
        let mut implicit = 0;
        let mut variables = 0;
        let mut unknown = 0;
        for (_, expr) in eligible() {
            match expr {
                CallQualifier::Class(name, args) => {
                    if let Some(id) = self.owner(name)
                        && let Some((site, count)) = remaining.get_mut(&id)
                        && *count > 0
                    {
                        *count -= 1;
                        total += usize::from(self.accepts_class(*site, args));
                    }
                }
                CallQualifier::Implicit | CallQualifier::NonClass => implicit += 1,
                CallQualifier::Variable => variables += 1,
                CallQualifier::Unknown => unknown += 1,
                CallQualifier::Super => {}
            }
        }
        let mut available = 0;
        let mut direct = 0;
        let mut roots = 0;
        for (site, count) in remaining.values() {
            available += count;
            if self.views.contains_key(&site.receiver) {
                direct += count;
            }
            if self.roots.contains(&site.first_signature) {
                roots += count;
            }
        }
        total + available.min(implicit + variables.min(roots) + unknown.min(direct))
    }
}

impl Session {
    pub(in crate::calls::platform) fn contracts(
        &self,
        db: &Snapshot,
        target: SymbolId,
        keys: &[u32],
        project: &Project,
        budget: &Budget,
        mut add: impl FnMut(u32) -> Result<()>,
    ) -> Result<()> {
        let graph = &self.data.graph;
        let Some(owner) = db.owner_type(target) else {
            return Ok(());
        };
        let views = Resolver::new(db)
            .call_ancestors(owner)
            .into_iter()
            .filter_map(|(class, args)| Some((graph.class_key(db, class)?, args)))
            .collect();
        let mut scope = Scope {
            graph,
            views,
            roots: HashSet::new(),
        };
        let mut methods = HashMap::<u32, Method>::new();
        let mut callers = BTreeMap::<u32, Vec<Site>>::new();
        let Some(&first) = keys.first() else {
            return Ok(());
        };
        let name = graph.methods[first as usize].name;
        let arity = db.symbol(target).params.len();
        for &key in keys {
            let method = graph.methods[key as usize];
            graph.references(method, budget, &mut add)?;
            if graph.bases(method, budget)?.is_empty() {
                scope.roots.insert(method.owner);
            }
            methods.insert(method.owner, method);
        }
        let mut declarations = HashMap::new();
        let mut count = 0;
        for (i, call) in graph.invoking(name).iter().enumerate() {
            if i % 128 == 0 {
                budget.check()?;
            }
            if call.special() || descriptor::arity(graph.text(call.descriptor())) != Some(arity) {
                continue;
            }
            let declared = declarations
                .entry((call.owner, call.descriptor()))
                .or_insert_with(|| {
                    graph.inherited_declaration(call.owner, name, call.descriptor())
                });
            if let Some((id, first_signature)) = *declared
                && let Some(method) = methods.get(&id)
                && graph.matches(*method, call.owner, call.descriptor())
            {
                count += 1;
                ensure!(count <= 262144, "SDK contract reference limit exceeded");
                callers.entry(call.caller).or_default().push(Site {
                    receiver: call.owner,
                    first_signature,
                });
            }
        }
        let mut index = if self.catalog.sdk_sources && !callers.is_empty() {
            Some(self.index(budget)?)
        } else {
            None
        };
        if let Some(index) = index.as_mut() {
            let facts = &mut index.memo.qualifiers;
            if facts.collect(self, project, name, callers.keys().copied(), budget)?
                && let Some(file) = &index.file
            {
                let _ = file.write(&index.memo, budget);
            }
        }
        for (caller, sites) in callers {
            budget.check()?;
            let expressions = index
                .as_ref()
                .and_then(|i| i.memo.qualifiers.get(caller, name))
                .unwrap_or_default();
            for _ in 0..scope.usages(&sites, expressions, arity) {
                add(caller)?;
            }
        }
        Ok(())
    }
}
