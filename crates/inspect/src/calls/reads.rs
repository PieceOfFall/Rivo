//! Only identity-preserving reads can participate in null guards and
//! repeated predicate checks. A method name is never sufficient evidence.
use rivo_java::{Resolver, Snapshot, SymbolId, annotations};
use rivo_syntax::Kind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReadKind {
    Mutable,
    Immutable,
}

pub(crate) fn read_kind(db: &Snapshot, method: SymbolId) -> Option<ReadKind> {
    let declaration = db.symbol(method);
    if declaration.kind != Kind::Method
        || !declaration.params.is_empty()
        || declaration.has_flag("synchronized")
    {
        return None;
    }
    let unit = db.unit(method.file);
    if let Some(start) = unit.returned_member(method.local) {
        let id = db.reference_at(method.file, start)?;
        let target = Resolver::new(db).definition(id)?.symbol;
        let field = db.symbol(target);
        if field.kind != Kind::Field || field.has_flag("volatile") {
            return None;
        }
        return Some(if field.has_flag("final") {
            ReadKind::Immutable
        } else {
            ReadKind::Mutable
        });
    }
    declaration
        .annotations
        .iter()
        .any(|a| {
            annotations::imported(unit, &a.name) == "org.jetbrains.annotations.Contract"
                && annotations::arguments(a).any(|v| v == ("pure", "true"))
        })
        .then_some(ReadKind::Mutable)
}
