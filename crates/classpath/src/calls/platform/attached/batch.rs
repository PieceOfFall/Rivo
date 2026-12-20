//! Parse a bounded window with at most three temporary helpers. Drain in
//! archive order so symbol IDs, error selection, and semantic batch boundaries
//! do not depend on which file happened to finish first.
use super::{Document, Location, Origin, scope::View};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::Source;
use std::sync::atomic::{AtomicUsize, Ordering};

const FILES: usize = 12;
const BYTES: usize = 384 << 10;

pub(super) struct Batch<'a, F> {
    budget: &'a Budget,
    sink: F,
    view: View<'a>,
    items: Vec<(Document, Origin)>,
    bytes: usize,
    threads: usize,
}

impl<'a, F: FnMut(&Location, Origin, Source) -> Result<()>> Batch<'a, F> {
    pub(super) fn new(budget: &'a Budget, sink: F) -> Self {
        Self {
            budget,
            sink,
            view: View::Full,
            items: Vec::new(),
            bytes: 0,
            threads: std::thread::available_parallelism().map_or(1, |n| n.get().min(4)),
        }
    }

    /// Only for ephemeral SDK qualifier facts. Source-only graph nodes
    /// retain local symbol IDs and always require the full caller view.
    pub(super) fn qualifiers_for(mut self, name: &'a str) -> Self {
        self.view = View::Qualifier(name);
        self
    }

    pub(super) fn with_cache(mut self, cache: &'a super::parsed::Parsed) -> Self {
        self.view = View::Cached(cache);
        self
    }

    pub(super) fn push(&mut self, doc: Document, origin: Origin) -> Result<()> {
        self.budget.check()?;
        if self.items.len() == FILES || self.bytes + doc.text.len() > BYTES {
            self.flush()?;
        }
        self.bytes += doc.text.len();
        self.items.push((doc, origin));
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        let budget = self.budget;
        let view = self.view;
        budget.check()?;
        if self.threads == 1 || self.items.len() < 2 || self.bytes < 32 << 10 {
            for (doc, origin) in self.items.drain(..) {
                (self.sink)(&doc.location, origin, doc.parse_for(view, budget)?)?;
            }
        } else {
            let parsed = self.parse_split()?;
            for ((doc, origin), source) in self.items.drain(..).zip(parsed) {
                budget.check()?;
                (self.sink)(&doc.location, origin, source?)?;
            }
        }
        self.bytes = 0;
        Ok(())
    }

    fn parse_split(&self) -> Result<Vec<Result<Source>>> {
        // The largest compilation units can dwarf their neighbours. Start
        // those first, then let each parser take the next unclaimed file.
        let mut order: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, (d, _))| (i, d))
            .collect();
        order.sort_unstable_by_key(|(_, d)| std::cmp::Reverse(d.text.len()));
        let threads = self
            .threads
            .min(order.len())
            .min(self.bytes.div_ceil(80 << 10).max(2));
        let next = AtomicUsize::new(0);
        let budget = self.budget;
        let view = self.view;
        let parse = || {
            let mut results = Vec::new();
            while let Some(&(i, doc)) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                results.push((i, doc.parse_for(view, budget)));
            }
            results
        };
        std::thread::scope(|scope| {
            let mut workers = Vec::new();
            for _ in 1..threads {
                let Ok(worker) = std::thread::Builder::new()
                    .name("rivo-sdk-parse".into())
                    .spawn_scoped(scope, parse)
                else {
                    // Existing workers and this thread drain the same queue.
                    break;
                };
                workers.push(worker);
            }
            let mut sources = parse();
            for worker in workers {
                sources.extend(
                    worker
                        .join()
                        .map_err(|_| anyhow::anyhow!("SDK parser failed"))?,
                );
            }
            sources.sort_unstable_by_key(|(index, _)| *index);
            Ok(sources.into_iter().map(|(_, source)| source).collect())
        })
    }

    pub(super) fn finish(mut self) -> Result<()> {
        self.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::{Batch, Document, Location, Origin};
    use anyhow::Result;
    use rivo_core::Budget;

    fn doc(n: usize, padding: usize) -> Document {
        Document {
            location: Location {
                root: 1,
                entry: format!("Unit{n}.java"),
            },
            text: format!("class Unit{n} {{ int n={n}; }}{}", " ".repeat(padding)),
        }
    }

    #[test]
    fn declaration_ids_remain_in_input_order_across_windows_and_large_files() -> Result<()> {
        let budget = Budget::seconds(10);
        let mut names = Vec::new();
        let mut batch = Batch::new(&budget, |location, origin, source| {
            let expected = names.len();
            assert_eq!(source.path, location.entry);
            assert!(matches!(origin,Origin::Detached(i) if i==expected));
            names.push(source.unit.symbols[0].name.to_string());
            Ok(())
        });
        for n in 0..37 {
            let size = if n == 13 {
                640 << 10
            } else {
                (1 + n % 4) << 13
            };
            batch.push(doc(n, size), Origin::Detached(n))?;
        }
        batch.finish()?;
        assert_eq!(
            names,
            (0..37).map(|n| format!("Unit{n}")).collect::<Vec<_>>()
        );
        Ok(())
    }

    #[test]
    fn cancelled_work_never_reaches_the_consumer() -> Result<()> {
        let budget = Budget::seconds(10);
        let mut batch = Batch::new(&budget, |_, _, _| panic!("unexpected source"));
        batch.push(doc(0, 32000), Origin::Compiled)?;
        batch.push(doc(1, 32000), Origin::Compiled)?;
        budget.cancel.cancel();
        assert!(batch.finish().is_err());
        Ok(())
    }
}
