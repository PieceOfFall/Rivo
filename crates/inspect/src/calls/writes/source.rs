//! Verify that a compact update only changes this object's own state.
use super::super::reads::primitive_input;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::{Kind, SimpleBody, UseKind, java_primitive};

fn isolated(db: &Snapshot, class: SymbolId) -> bool {
    let target = db.symbol(class);
    if target.kind != Kind::Class || !target.parents.is_empty() || target.is_anonymous() {
        return false;
    }
    // An explicit constructor may publish "this". Reject unknown or
    // executable bodies, including delegating constructors.
    let unit = db.unit(class.file);
    unit.simple_body(class.local) != Some(SimpleBody::UnverifiedInitializer)
        && unit.symbols.len() <= 4096
        && unit.symbols.iter().enumerate().all(|(i, s)| {
            s.owner != Some(class.local)
                || s.kind != Kind::Constructor
                || unit.simple_body(i as u32) == Some(SimpleBody::EmptyConstructor)
        })
}

pub(super) fn mutates(resolver: &mut Resolver<'_>, method: SymbolId, chained: bool) -> Option<()> {
    let db = resolver.db;
    let m = db.symbol(method);
    if m.kind != Kind::Method || m.has_flag("static") || m.has_flag("synchronized") {
        return None;
    }
    let SimpleBody::Updates {
        field,
        input,
        returns_this,
    } = db.unit(method.file).simple_body(method.local)?
    else {
        return None;
    };
    let owner = db.owner_type(method)?;
    // A final method can still be called on a subclass whose constructor
    // publishes the receiver. Only accept classes with a known construction.
    if !db.symbol(owner).has_flag("final") && !db.unit(owner.file).is_local_type(owner.local) {
        return None;
    }
    if (chained && !returns_this) || !isolated(db, owner) {
        return None;
    }
    let id = db.reference_at(method.file, field)?;
    let target = resolver.definition(id)?;
    let s = db.symbol(target.symbol);
    if target.parameter.is_some()
        || s.kind != Kind::Field
        || db.owner_type(target.symbol)? != owner
        || s.has_flag("static")
        || s.has_flag("volatile")
        || !java_primitive(&s.ty)
    {
        return None;
    }
    if let Some(at) = input {
        let id = db.reference_at(method.file, at)?;
        if db.reference(id).kind == UseKind::Call {
            let api = resolver.api_method(id, None)?;
            if api.owner != "java.lang.String" || api.name != "length" || !api.params.is_empty() {
                return None;
            }
        } else if !primitive_input(resolver, method, at) {
            return None;
        }
    }
    Some(())
}
