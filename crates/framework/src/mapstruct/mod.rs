//! Source-level MapStruct bindings. Each path segment points to a real
//! project declaration. No mapper implementation is synthesized or executed.
mod paths;
mod properties;
mod report;
pub(crate) mod rules;
use anyhow::{Result, ensure};
pub use paths::Step;
use paths::{Context, Path};
use properties::Catalog;
use rivo_core::Budget;
use rivo_java::{Definition, Resolver, Snapshot, SymbolId};
use rivo_syntax::{Kind, Lang};
use rules::{Literal, attribute};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub type Cache = crate::cache::RevisionCache<Mappings>;
impl Cache {
    pub fn resolve(&self, db: &Arc<Snapshot>, budget: &Budget) -> Result<Arc<Mappings>> {
        self.get_or_build(db, budget, Mappings::collect)
    }
}

struct Binding {
    method: SymbolId,
    source: Option<Path>,
    target: Path,
    rule: &'static str,
    update: bool,
}
impl Binding {
    fn steps(&self) -> impl Iterator<Item = (&Step, &'static str)> {
        self.source
            .iter()
            .flat_map(|p| p.steps.iter())
            .map(|s| (s, "MapStructSource"))
            .chain(self.target.steps.iter().map(|s| (s, "MapStructTarget")))
    }
}

#[derive(Default)]
pub struct Mappings {
    rows: Vec<Binding>,
    reverse: BTreeMap<Definition, Vec<usize>>,
    partial: BTreeSet<SymbolId>,
    segments: usize,
}

impl Mappings {
    pub fn collect(db: &Snapshot, budget: &Budget) -> Result<Self> {
        let mut result = Self::default();
        let mut catalog = Catalog::default();
        let resolver = Resolver::new(db);
        for (file, src) in db.files.iter().enumerate() {
            if file % 128 == 0 {
                budget.check()?;
            }
            let unit = &src.unit;
            if unit.lang != Lang::Java {
                continue;
            }
            for (n, s) in unit.symbols.iter().enumerate() {
                if s.kind != Kind::Method || s.has_flag("static") || s.has_flag("default") {
                    continue;
                }
                let Some(owner) = s.owner.and_then(|o| unit.symbols.get(o as usize)) else {
                    continue;
                };
                if !matches!(owner.kind, Kind::Interface | Kind::Class)
                    || attribute(unit, &owner.annotations, "Mapper").is_none()
                    || (owner.kind == Kind::Class && !s.has_flag("abstract"))
                {
                    continue;
                }
                let method = SymbolId {
                    file: file as u32,
                    local: n as u32,
                };
                budget.check()?;
                let ctx = Context::new(&resolver, method);
                let (rules, automatic, partial) = rules::mappings(unit, s);
                if partial {
                    result.partial.insert(method);
                }
                let mut assigned = BTreeSet::new();
                for rule in rules {
                    budget.check()?;
                    assigned.insert(rule.target.text.split('.').next().unwrap_or_default());
                    let from = rule
                        .source
                        .map(|raw| Path::trace(&resolver, &mut catalog, &ctx, raw, true, budget))
                        .transpose()?;
                    let to =
                        Path::trace(&resolver, &mut catalog, &ctx, rule.target, false, budget)?;
                    if !to.resolved || from.as_ref().is_some_and(|p| !p.resolved) {
                        result.partial.insert(method);
                    }
                    result.add(Binding {
                        method,
                        source: from,
                        target: to,
                        rule: rule.kind,
                        update: ctx.update,
                    })?;
                }
                if automatic && let Some(target) = ctx.target {
                    let properties = catalog
                        .list(&resolver, target, false, budget)?
                        .keys()
                        .cloned()
                        .collect::<Vec<_>>();
                    for name in properties {
                        budget.check()?;
                        if assigned.contains(name.as_str()) {
                            continue;
                        }
                        let raw = Literal::implicit(&name);
                        let source = Path::trace(&resolver, &mut catalog, &ctx, raw, true, budget)?;
                        if !source.resolved {
                            continue;
                        }
                        let target =
                            Path::trace(&resolver, &mut catalog, &ctx, raw, false, budget)?;
                        if !target.resolved {
                            result.partial.insert(method);
                            continue;
                        }
                        result.add(Binding {
                            method,
                            source: Some(source),
                            target,
                            rule: "implicit",
                            update: ctx.update,
                        })?;
                    }
                }
            }
        }
        Ok(result)
    }
    fn add(&mut self, row: Binding) -> Result<()> {
        ensure!(
            self.rows.len() < 32768,
            "MapStruct index exceeds 32768 mappings"
        );
        let index = self.rows.len();
        for (step, _) in row.steps() {
            self.segments += 1;
            ensure!(
                self.segments <= 131072,
                "MapStruct index exceeds 131072 path components"
            );
            let links = self.reverse.entry(step.definition).or_default();
            if links.last() != Some(&index) {
                links.push(index);
            }
        }
        self.rows.push(row);
        Ok(())
    }
    pub fn links(
        &self,
        definition: Definition,
    ) -> impl Iterator<Item = (SymbolId, &Step, &'static str)> {
        self.reverse
            .get(&definition)
            .into_iter()
            .flatten()
            .flat_map(move |&index| {
                let row = &self.rows[index];
                row.steps()
                    .filter(move |(step, _)| step.definition == definition)
                    .map(move |(step, kind)| (row.method, step, kind))
            })
    }
    pub fn same_bindings(&self, after: &Self) -> bool {
        self.partial == after.partial
            && self.rows.len() == after.rows.len()
            && self.rows.iter().zip(&after.rows).all(|(before, after)| {
                before.method == after.method
                    && before.rule == after.rule
                    && before
                        .steps()
                        .map(|(s, kind)| (kind, s.definition))
                        .eq(after.steps().map(|(s, kind)| (kind, s.definition)))
            })
    }
}
