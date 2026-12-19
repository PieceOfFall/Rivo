use super::{Definition, Resolved, Resolver, types::Ty};
use super::{
    applicability::{Applicable, Phase, SourceArguments},
    specificity::Candidate,
};
use crate::SymbolId;
use rivo_syntax::{Kind, Reference, UseKind};

impl Resolver<'_> {
    pub(super) fn member(&self, file: u32, receiver: &Ty, r: &Reference, args: &[Ty]) -> Resolved {
        let mut candidates = Vec::new();
        let release = self.db.release(file);
        let mut synthetic = None;
        for (class, ty, level) in self.lineage(receiver) {
            if r.kind == UseKind::New && level != 0 {
                break;
            }
            let unit = self.db.unit(class.file);
            let inherited = self.member_params(class, &ty);
            for (local, s) in unit.symbols.iter().enumerate() {
                if s.owner != Some(class.local)
                    || s.kind == Kind::Local
                    || (s.kind.is_type() && unit.is_local_type(local as u32))
                    || (level > 0 && s.has_flag("private"))
                {
                    continue;
                }
                let id = SymbolId {
                    file: class.file,
                    local: local as u32,
                };
                if synthetic.is_none()
                    && s.kind == Kind::Field
                    && matches!(r.kind, UseKind::Call | UseKind::MethodRef)
                    && (!s.annotations.is_empty() || !self.db.symbol(class).annotations.is_empty())
                {
                    synthetic = self.lombok_accessor(id, &ty, r, args, &inherited);
                }
                if s.name != r.name {
                    continue;
                }
                match r.kind {
                    UseKind::Value if !s.kind.callable() => {
                        let result = if s.kind.is_type() {
                            Ty::named(self.db.fqn(id))
                        } else {
                            self.ty(id.file, s.owner, &s.ty, &inherited)
                        };
                        return Resolved::bound(id, result);
                    }
                    UseKind::Call if s.kind == Kind::Method => {}
                    UseKind::New if s.kind == Kind::Constructor => {}
                    UseKind::MethodRef if s.kind == Kind::Method => {}
                    _ => continue,
                }
                let choice = if r.kind == UseKind::MethodRef {
                    Some(Applicable {
                        phase: Phase::Strict,
                        score: 0,
                        result: self.ty(id.file, s.owner, &s.ty, &inherited),
                        uncertain: false,
                    })
                } else {
                    self.applicable(
                        id,
                        args,
                        &inherited,
                        release,
                        SourceArguments::invocation(file, r),
                    )
                };
                if let Some(call) = choice {
                    candidates.push(Candidate { id, level, call });
                }
            }
            // Named member types in binary libraries have their own
            // class files. The enclosing class lists their ownership.
            if r.kind == UseKind::Value
                && let Some(name) = unit
                    .binary_inners
                    .iter()
                    .find(|n| n.rsplit('.').next() == Some(r.name.as_str()))
                && let [inner] = self.db.types_named(name)
                && (level == 0 || !self.db.symbol(*inner).has_flag("private"))
            {
                return Resolved::bound(*inner, Ty::named(name));
            }
            let s = self.db.symbol(class);
            if r.kind == UseKind::Call
                && args.is_empty()
                && s.kind == Kind::Record
                && let Some((i, param)) =
                    s.params.iter().enumerate().find(|(_, p)| p.name == r.name)
            {
                synthetic = Some(Resolved::bound(
                    Definition {
                        symbol: class,
                        parameter: Some(i as u32),
                    },
                    self.ty(class.file, Some(class.local), &param.ty, &inherited),
                ));
            }
        }
        if !candidates.is_empty() {
            return self.choose(candidates, file, receiver, args, r.kind);
        }
        if let Some(synthetic) = synthetic {
            return synthetic;
        }
        if let Some(generated) = self.lombok_build_call(receiver, r, args) {
            return generated;
        }
        // Generic projections for common Java collection calls when sources
        // for the standard library are not loaded. Never invent a declaration.
        if r.kind == UseKind::Call {
            let base = receiver.name.rsplit('.').next().unwrap_or("");
            let projected = match (base, r.name.as_str()) {
                ("Map" | "HashMap" | "LinkedHashMap", "get" | "getOrDefault" | "put") => {
                    receiver.args.get(1)
                }
                (
                    "List" | "ArrayList" | "LinkedList" | "Optional" | "Iterator" | "Deque"
                    | "Queue",
                    "get" | "orElse" | "orElseThrow" | "next" | "peek" | "poll" | "getFirst"
                    | "getLast",
                ) => receiver.args.first(),
                _ => None,
            };
            if let Some(ty) = projected {
                return Resolved::inferred(ty.clone());
            }
            if let Some(ty) = self
                .platform_return(receiver, &r.name, args.len())
                .or_else(|| self.fixed_api_result(file, receiver, &r.name, args))
            {
                return Resolved::inferred(ty);
            }
        }
        Resolved::default()
    }
}
