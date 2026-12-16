//! An anonymous method can be found by its own short name or its
//! immediate base type. A fully qualified, parenthesized Java signature
//! instead searches methods lexically declared inside the named class.
//! None of these navigation aliases are used for binding or refactoring.
use super::{CallQuery, Resolver, Snapshot, SymbolId};
use rivo_syntax::Kind;

impl Snapshot {
    pub(crate) fn anonymous_method(&self, id: SymbolId) -> Option<SymbolId> {
        if self.symbol(id).kind != Kind::Method {
            return None;
        }
        self.owner_type(id)
            .filter(|&class| self.symbol(class).is_anonymous())
    }
}

impl CallQuery<'_> {
    pub(super) fn matches_anonymous(
        &self,
        resolver: &Resolver<'_>,
        id: SymbolId,
        class: SymbolId,
        owner: &str,
    ) -> bool {
        let db = resolver.db;
        if owner.starts_with("anonymous ") {
            return db.tree_signature(id, true) == self.raw;
        }
        if self.parameters.is_some() {
            return db
                .owner_type(class)
                .is_some_and(|outer| db.fqn(outer) == owner);
        }
        let Some(raw) = db.symbol(class).parents.first() else {
            return false;
        };
        let base = resolver.type_name(class, raw);
        (base == owner || base.rsplit('.').next() == Some(owner))
            && !resolver.inherited_call_member(id)
    }
}
