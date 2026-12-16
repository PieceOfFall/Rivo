//! Resolve Lombok accessors against source fields. Builder factory and
//! terminal calls carry type information only, not a writable definition.
use super::{
    Resolved, Resolver,
    types::{Bindings, Ty},
};
use crate::{SymbolId, lombok::Role};
use rivo_syntax::{Kind, Reference, UseKind};

impl Resolver<'_> {
    pub(super) fn lombok_accessor(
        &self,
        id: SymbolId,
        receiver: &Ty,
        r: &Reference,
        args: &[Ty],
        bindings: &Bindings,
    ) -> Option<Resolved> {
        let s = self.db.symbol(id);
        let generated = self.db.lombok_members(id);
        let method = generated.iter().find(|m| {
            m.role != Role::BuilderSetter
                && m.name == r.name
                && (r.kind == UseKind::MethodRef || m.arity() == args.len())
        })?;
        let field_ty = self.ty(id.file, s.owner, &s.ty, bindings);
        if let [actual] = args
            && self.conversion(actual, &field_ty).is_none()
        {
            return None;
        }
        let ret = if method.role == Role::Getter {
            field_ty
        } else if method.chain {
            receiver.clone()
        } else {
            Ty::named("void")
        };
        Some(Resolved::bound(id, ret))
    }

    pub(super) fn lombok_build_call(
        &self,
        receiver: &Ty,
        r: &Reference,
        args: &[Ty],
    ) -> Option<Resolved> {
        if r.kind != UseKind::Call {
            return None;
        }
        if let Some(owner) = self.class(receiver) {
            if !args.is_empty() {
                return None;
            }
            let builder = self.db.lombok_builder(owner)?;
            if r.name == builder.factory || (builder.to_builder && r.name == "toBuilder") {
                let mut ty = Ty::named(builder.class_name);
                ty.args = receiver.args.clone();
                return Some(Resolved::inferred(ty));
            }
            return None;
        }
        let (outer, _) = receiver.name.rsplit_once('.')?;
        let [class] = self.db.types_named(outer) else {
            return None;
        };
        let builder = self.db.lombok_builder(*class)?;
        if builder.class_name != receiver.name {
            return None;
        }
        let mut ty = Ty::named(outer);
        ty.args = receiver.args.clone();
        if args.is_empty() && r.name == builder.build {
            return Some(Resolved::inferred(ty));
        }
        let [actual] = args else {
            return None;
        };
        let bindings = self.class_params(*class, &ty);
        let unit = self.db.unit(class.file);
        for (n, field) in unit.symbols.iter().enumerate() {
            if field.kind != Kind::Field || field.owner != Some(class.local) {
                continue;
            }
            let id = SymbolId {
                file: class.file,
                local: n as u32,
            };
            if self
                .db
                .lombok_members(id)
                .iter()
                .any(|m| m.role == Role::BuilderSetter && m.name == r.name)
                && self
                    .conversion(
                        actual,
                        &self.ty(class.file, field.owner, &field.ty, &bindings),
                    )
                    .is_some()
            {
                return Some(Resolved::bound(id, receiver.clone()));
            }
        }
        None
    }
}
