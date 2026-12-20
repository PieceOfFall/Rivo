//! The SDK bytecode index has no postings for code in Javadoc. Read
//! source files containing the requested identifier inside a snippet
//! comment, then bind the examples using the regular dispatch search.
use super::{Budget, Document, Result, Session, ensure};
use rivo_java::{Snapshot, SnippetCaller, SnippetCalls, SymbolId};

impl Session {
    pub(in crate::calls) fn snippet_callers(
        &self,
        db: &Snapshot,
        target: SymbolId,
        calls: &SnippetCalls,
        budget: &Budget,
    ) -> Result<Vec<(String, SnippetCaller)>> {
        if !self.catalog.sdk_sources {
            return Ok(vec![]);
        }
        let name = &db.symbol(target).name;
        let (locations, parsed) = {
            let index = self.index(budget)?;
            let Some(ids) = index.memo.scan.examples.get(name) else {
                return Ok(vec![]);
            };
            let locations: Vec<_> = ids
                .iter()
                .filter_map(|id| index.source_entries.get(id).cloned())
                .collect();
            (locations, index.parsed.clone())
        };
        let mut bytes = 0;
        let mut found = Vec::new();
        for loc in locations {
            budget.check()?;
            let data = self.catalog.archives.content(&loc, budget)?;
            bytes += data.len();
            ensure!(
                bytes <= super::MAX_SOURCE_BYTES,
                "SDK example source limit exceeded"
            );
            let Ok(text) = String::from_utf8(data) else {
                continue;
            };
            let mut source = Document {
                location: loc,
                text,
            }
            .parse_for(super::scope::View::Cached(&parsed), budget)?;
            if !source
                .unit
                .doc_references
                .iter()
                .any(|link| link.is_java_snippet && link.text.contains(name))
            {
                continue;
            }
            // Keep snippet hosts out of the reference index. The declaration
            // overlay supplies only type definitions and their Java context.
            let unit = std::sync::Arc::make_mut(&mut source.unit);
            let docs = std::mem::take(&mut unit.doc_references);
            unit.discard_references();
            unit.doc_references = docs;
            let file = db.files.len() as u32;
            let view = db.with_declarations_at(vec![source], self.catalog.sdk_release, budget)?;
            if view.files.len() == db.files.len() {
                continue;
            }
            for caller in calls.attached(&view, file, target, budget)? {
                ensure!(found.len() < 16384, "Too many injected SDK callers");
                found.push((view.path(file).to_owned(), caller));
            }
        }
        Ok(found)
    }
}
