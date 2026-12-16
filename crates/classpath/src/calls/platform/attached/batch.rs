//! Parse a bounded window with at most one temporary helper. Drain in
//! archive order so symbol IDs, error selection, and semantic batch boundaries
//! do not depend on which file happened to finish first.
use super::{Document, Location, Origin};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::Source;

const FILES: usize = 12;
const BYTES: usize = 384 << 10;

pub(super) struct Batch<'a, F> {
    budget: &'a Budget,
    sink: F,
    items: Vec<(Document, Origin)>,
    bytes: usize,
}

impl<'a, F: FnMut(&Location, Origin, Source) -> Result<()>> Batch<'a, F> {
    pub(super) fn new(budget: &'a Budget, sink: F) -> Self {
        Self {
            budget,
            sink,
            items: Vec::new(),
            bytes: 0,
        }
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
        budget.check()?;
        if self.items.len() < 2 || self.bytes < 32 << 10 {
            for (doc, origin) in self.items.drain(..) {
                (self.sink)(&doc.location, origin, doc.parse(budget)?)?;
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
        // Balance by source bytes. A single large SDK file can dwarf its
        // neighbours, so splitting by file count often leaves one side idle.
        let mut bytes = 0;
        let at = (1..self.items.len())
            .min_by_key(|&i| {
                bytes += self.items[i - 1].0.text.len();
                self.bytes.abs_diff(2 * bytes)
            })
            .expect("at least two documents");
        let (left, right) = self.items.split_at(at);
        let budget = self.budget;
        let parse = |items: &[(Document, Origin)]| {
            items
                .iter()
                .map(|(doc, _)| doc.parse(budget))
                .collect::<Vec<_>>()
        };
        std::thread::scope(|scope| {
            let worker = std::thread::Builder::new()
                .name("rivo-sdk-parse".into())
                .spawn_scoped(scope, || parse(right));
            let mut sources = parse(left);
            sources.extend(match worker {
                Ok(handle) => handle
                    .join()
                    .map_err(|_| anyhow::anyhow!("SDK parser failed"))?,
                Err(_) => parse(right),
            });
            Ok(sources)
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
