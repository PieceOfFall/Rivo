//! Method references have no argument list of their own. Resolve the target
//! descriptor first. For Type::method, an instance candidate consumes the
//! descriptor's first parameter as its receiver. A static candidate does not.
use super::{Resolver, Ty};
use crate::{
    RefId,
    resolve::{Resolved, applicability::SourceArguments, specificity::Candidate},
};
use rivo_syntax::{Expr, Kind, UseKind};

impl Resolver<'_> {
    pub(in crate::resolve) fn type_qualifier(&mut self, id: RefId) -> bool {
        let r = self.db.reference(id);
        match &r.receiver {
            Expr::Ref(start) => {
                let Some(at) = self.db.reference_at(id.file, *start) else {
                    return false;
                };
                let binding = self.resolve(at);
                let Some(d) = binding.def else {
                    // When reading just an SDK caller, its type may only
                    // exist in the archive catalog. Never bypass a variable
                    // binding, even if the spelling is also a class name.
                    let input = self.db.reference(at);
                    return input.kind == UseKind::Type
                        || (input.kind == UseKind::Value
                            && binding.ambiguous.is_empty()
                            && binding.ty.name.rsplit('.').next() == Some(input.name.as_str())
                            && self.catalog.is_some_and(|known| known(&binding.ty.name)));
                };
                d.parameter.is_none() && self.db.symbol(d.symbol).kind.is_type()
            }
            Expr::Typed(_) => self
                .db
                .unit(id.file)
                .functional_site(r.at.start)
                .is_some_and(|site| {
                    matches!(
                        site.kind,
                        rivo_syntax::FunctionalKind::MethodRef {
                            type_qualifier: true
                        }
                    )
                }),
            _ => false,
        }
    }

    pub(in crate::resolve) fn method_reference(
        &mut self,
        id: RefId,
        receiver: &Ty,
    ) -> Option<Resolved> {
        let db = self.db;
        let r = db.reference(id);
        let shape = self.functional_shape(id.file, r.owner(), r.at.start, 0)?;
        let by_type = self.type_qualifier(id);
        let release = db.release(id.file);
        let mut statics = Vec::new();
        let mut instances = Vec::new();
        let mut overloads = Vec::new();
        let instance_args = if by_type {
            shape.inputs.split_first().and_then(|(first, rest)| {
                (first.unknown() || self.conversion_at(first, receiver, release).is_some())
                    .then_some(rest)
            })
        } else {
            Some(shape.inputs.as_slice())
        };
        for (class, ty, level) in self.lineage(receiver) {
            let inherited = self.member_params(class, &ty);
            for &method in db.named(&r.name) {
                if method.file != class.file {
                    continue;
                }
                let s = db.symbol(method);
                if s.owner != Some(class.local)
                    || s.kind != Kind::Method
                    || (level > 0 && s.has_flag("private"))
                {
                    continue;
                }
                let static_method = s.has_flag("static");
                if static_method
                    && (!by_type || level > 0 && db.symbol(class).kind == Kind::Interface)
                {
                    continue;
                }
                overloads.push(method);
                let args = if static_method {
                    shape.inputs.as_slice()
                } else if let Some(args) = instance_args {
                    args
                } else {
                    continue;
                };
                let Some(call) = self.applicable(
                    method,
                    args,
                    &inherited,
                    release,
                    SourceArguments::invocation(id.file, r),
                ) else {
                    continue;
                };
                let candidate = Candidate {
                    id: method,
                    level,
                    call,
                };
                if static_method {
                    statics.push(candidate);
                } else {
                    instances.push(candidate);
                }
            }
        }
        if overloads.is_empty() {
            return None;
        }
        let result = match (statics.is_empty(), instances.is_empty()) {
            (false, true) => self.choose(
                statics,
                id.file,
                receiver,
                &shape.inputs,
                UseKind::Call,
                None,
            ),
            (true, false) => self.choose(
                instances,
                id.file,
                receiver,
                instance_args?,
                UseKind::Call,
                None,
            ),
            _ => Resolved {
                ambiguous: overloads,
                ..Default::default()
            },
        };
        Some(result)
    }
}
