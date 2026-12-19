//! A negative arity match can save overload resolution. A positive match
//! is only a hint. Each predicate owns its cache in the immutable snapshot.
use crate::{RefId, Snapshot, SymbolId, annotations};
use parking_lot::Mutex;
use rivo_java_se::descriptor::ArgumentCounts;
use rivo_syntax::Kind;
use std::collections::HashMap;

const MAX_NAMES: usize = 16_384;
const MAX_KEY_BYTES: usize = 256;
const MAX_OVERLOADS: usize = 4_096;

#[derive(Default)]
pub(super) struct ArityCache(Mutex<HashMap<Box<str>, ArgumentCounts>>);

impl ArityCache {
    pub(super) fn collect(
        &self,
        db: &Snapshot,
        name: &str,
        keep: impl Fn(SymbolId) -> bool,
    ) -> ArgumentCounts {
        if let Some(counts) = self.0.lock().get(name).copied() {
            return counts;
        }
        let declarations = db.named(name);
        if declarations.is_empty() {
            return ArgumentCounts::default();
        }
        // Exhausting the scan budget must fall back to resolution, not a
        // negative match. Never lock the map while resolving a declaration.
        if declarations.len() > MAX_OVERLOADS || name.len() > MAX_KEY_BYTES {
            return ArgumentCounts(u64::MAX);
        }
        let mut counts = ArgumentCounts::default();
        for &id in declarations {
            if keep(id) {
                let params = &db.symbol(id).params;
                counts.insert(
                    params.len(),
                    params.last().is_some_and(|p| p.ty.ends_with("...")),
                );
            }
        }
        let mut store = self.0.lock();
        if store.len() < MAX_NAMES {
            store.insert(name.into(), counts);
        }
        counts
    }
}

impl Snapshot {
    /// Can a declaration at this site carry a flow or nullability contract?
    /// Count indexed arguments, not syntax children, which include comments.
    pub fn may_have_flow_contract(&self, site: RefId) -> bool {
        let call = self.reference(site);
        self.resolution
            .contracts
            .collect(self, &call.name, |id| {
                let s = self.symbol(id);
                if s.kind != Kind::Method {
                    return false;
                }
                let unit = self.unit(id.file);
                unit.is_inferred_nullable(id.local)
                    || unit.type_annotations(s.at).is_some()
                    || s.annotations.iter().any(|a| {
                        matches!(
                            annotations::short(&a.name),
                            "Contract"
                                | "Nullable"
                                | "NonNull"
                                | "NotNull"
                                | "Nonnull"
                                | "CheckForNull"
                        )
                    })
                    || s.params.iter().any(|p| {
                        !unit.parameter_annotations(p).is_empty()
                            || unit.type_annotations(p.at).is_some()
                    })
            })
            .contains(call.args.len())
    }
}
