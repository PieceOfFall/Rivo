use super::{Definition, Resolved, Resolver, types::Ty};
use super::{
    applicability::{Applicable, Phase, SourceArguments},
    specificity::Candidate,
};
use crate::SymbolId;
use parking_lot::Mutex;
use rivo_syntax::{Kind, Reference, UseKind};
use std::{collections::HashMap, sync::Arc};

type Hierarchy = Arc<[(SymbolId, Ty, u32)]>;

/// Scoped to one immutable snapshot. The full receiver identifies the
/// substituted hierarchy, including raw types, captures and enclosing types.
#[derive(Default)]
pub(super) struct Cache(Mutex<Entries>);

#[derive(Default)]
struct Entries {
    chains: HashMap<Ty, Hierarchy>,
    bytes: usize,
}

fn type_storage(ty: &Ty) -> usize {
    size_of::<Ty>()
        + ty.name.len()
        + ty.enclosing.as_deref().map_or(0, type_storage)
        + ty.args.iter().map(type_storage).sum::<usize>()
}

impl Resolver<'_> {
    fn member_hierarchy(&self, receiver: &Ty) -> Hierarchy {
        const MAX_CHAINS: usize = 1024;
        const MAX_BYTES: usize = 2 << 20;
        // A caller-specific catalog can change which imports are visible.
        // Signature traversal also has distinct variable and Object rules.
        if self.catalog.is_some() || receiver.dims > 0 || receiver.unknown() {
            return self.lineage(receiver).into();
        }
        let cache = &self.db.resolution.members.0;
        {
            let entries = cache.lock();
            if let Some(chain) = entries.chains.get(receiver) {
                return chain.clone();
            }
        }
        let chain: Hierarchy = self.lineage(receiver).into();
        if chain.is_empty()
            || chain
                .iter()
                .any(|(id, _, _)| self.db.symbol(*id).is_anonymous())
        {
            return chain;
        }
        let bytes = type_storage(receiver)
            + chain
                .iter()
                .map(|(_, ty, _)| type_storage(ty) + size_of::<SymbolId>() + size_of::<u32>())
                .sum::<usize>();
        let mut entries = cache.lock();
        if entries.chains.len() < MAX_CHAINS
            && entries.bytes + bytes <= MAX_BYTES
            && !entries.chains.contains_key(receiver)
        {
            entries.bytes += bytes;
            entries.chains.insert(receiver.clone(), chain.clone());
        }
        chain
    }

    pub(super) fn member(&self, file: u32, receiver: &Ty, r: &Reference, args: &[Ty]) -> Resolved {
        let mut candidates = Vec::new();
        let mut rejected = Vec::new();
        let release = self.db.release(file);
        let mut synthetic = None;
        let hierarchy = self.member_hierarchy(receiver);
        // Interfaces and the synthetic array class expose the public
        // instance methods of Object without an explicit superclass in
        // the source. Do not make Object a declared parent of an interface
        // for override search, or let the protected clone shadow array clone.
        let implicit = if matches!(r.kind, UseKind::Call | UseKind::MethodRef)
            && (receiver.dims > 0
                || hierarchy
                    .first()
                    .is_some_and(|(c, _, _)| self.db.symbol(*c).kind == Kind::Interface))
            && let [object] = self.db.types_named("java.lang.Object")
            && !hierarchy.iter().any(|(c, _, _)| c == object)
        {
            let level = hierarchy.last().map_or(1, |(_, _, d)| d + 1);
            Some((*object, Ty::named("Object"), level))
        } else {
            None
        };
        let implicit_owner = implicit.as_ref().map(|(id, _, _)| *id);
        for &(class, ref ty, level) in hierarchy.iter().chain(implicit.iter()) {
            if r.kind == UseKind::New && level != 0 {
                break;
            }
            let unit = self.db.unit(class.file);
            let inherited = self.member_params(class, ty);
            for (local, s) in unit.symbols.iter().enumerate() {
                if s.owner != Some(class.local)
                    || s.kind == Kind::Local
                    || (s.kind.is_type() && unit.is_local_type(local as u32))
                    || (level > 0 && s.has_flag("private"))
                    || (implicit_owner == Some(class)
                        && (!s.has_flag("public") || s.has_flag("static")))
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
                    synthetic = self.lombok_accessor(id, ty, r, args, &inherited);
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
                        missing_class: false,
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
                } else if candidates.is_empty() && r.kind == UseKind::Call && rejected.len() <= 128
                {
                    rejected.push((id, ty));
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
            // Both the private component field and the implicit public
            // accessor navigate to the component. Keep the actual
            // receiver's type substitution for either view.
            if s.kind == Kind::Record
                && ((r.kind == UseKind::Call && args.is_empty())
                    || (r.kind == UseKind::Value
                        && level == 0
                        && self.db.in_private_scope(file, r.owner(), class)))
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
            return self.choose(candidates, file, receiver, args, r.kind, Some(r));
        }
        if let Some(synthetic) = synthetic {
            return synthetic;
        }
        if let Some(generated) = self.lombok_build_call(receiver, r, args) {
            return generated;
        }
        if !rejected.is_empty() && self.db.unit(file).lang == rivo_syntax::Lang::Java {
            return self.recover_call(file, r, &rejected);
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
