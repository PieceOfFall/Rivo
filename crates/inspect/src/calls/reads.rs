//! Only identity-preserving reads can participate in null guards and
//! repeated predicate checks. A method name is never sufficient evidence.
use rivo_java::{Resolver, Snapshot, SymbolId, annotations};
use rivo_syntax::{Kind, SimpleBody, java_primitive};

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

/// A field accessor may be implemented in another file. Its shape is a
/// syntax fact; volatile status and the binding must come from this snapshot.
pub(super) fn read_result(resolver: &mut Resolver<'_>, method: SymbolId, fixed: bool) -> bool {
    let db = resolver.db;
    let m = db.symbol(method);
    match db.unit(method.file).simple_body(method.local) {
        Some(SimpleBody::ReturnsMember(at)) if m.params.is_empty() => {
            let Some(id) = db.reference_at(method.file, at) else {
                return false;
            };
            resolver.definition(id).is_some_and(|d| {
                let s = db.symbol(d.symbol);
                d.parameter.is_none() && s.kind == Kind::Field && !s.has_flag("volatile")
            })
        }
        Some(SimpleBody::ReturnsLiteral) => fixed && m.params.is_empty(),
        Some(SimpleBody::Computes { left, right }) => {
            fixed
                && java_primitive(&m.ty)
                && [left, right]
                    .into_iter()
                    .flatten()
                    .all(|at| primitive_input(resolver, method, at))
        }
        _ => false,
    }
}

pub(super) fn primitive_input(resolver: &mut Resolver<'_>, method: SymbolId, at: u32) -> bool {
    let db = resolver.db;
    let Some(id) = db.reference_at(method.file, at) else {
        return false;
    };
    let Some(d) = resolver.definition(id) else {
        return false;
    };
    let target = db.symbol(d.symbol);
    if let Some(index) = d.parameter {
        return d.symbol == method
            && target
                .params
                .get(index as usize)
                .is_some_and(|p| java_primitive(&p.ty));
    }
    target.kind == Kind::Field && !target.has_flag("volatile") && java_primitive(&target.ty)
}
