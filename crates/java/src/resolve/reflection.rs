//! A reflective name is a source reference, distinct from an invocation.
//! Only the read-only compatibility tree permits a unique name fallback.
mod handles;
use super::{Resolved, Resolver, Ty};
use crate::{RefId, SymbolId};
use rivo_syntax::{Kind, LookupClass, LookupSite, MethodFactory};

impl Resolver<'_> {
    pub fn lookup_may_reference(&mut self, site: RefId, method: SymbolId) -> bool {
        let result = self.resolve(site);
        result.def.is_some_and(|d| d.symbol == method) || result.ambiguous.contains(&method)
    }

    /// Canonical type of a class literal or a primitive wrapper's TYPE field.
    pub fn lookup_parameter(&self, site: RefId, text: &str) -> Option<String> {
        let r = self.db.reference(site);
        let (raw, wrapper) = text
            .strip_suffix(".TYPE")
            .map_or((text, false), |t| (t, true));
        let ty = self.ty_at(site.file, r.owner(), raw, r.at.start);
        if !wrapper {
            return (!ty.unknown()).then(|| ty.display());
        }
        // Only the corresponding java.lang wrapper exposes the primitive
        // type. A project class named Integer may define any field TYPE.
        if self
            .class(&ty)
            .is_some_and(|id| !self.db.fqn(id).starts_with("java.lang."))
        {
            return None;
        }
        let primitive = match ty.name.as_str() {
            "Boolean" => "boolean",
            "Byte" => "byte",
            "Character" => "char",
            "Short" => "short",
            "Integer" => "int",
            "Long" => "long",
            "Float" => "float",
            "Double" => "double",
            _ => return None,
        };
        Some(primitive.to_owned())
    }

    fn loaded_class(&self, site: RefId, qualified: bool, binary: &str) -> Option<SymbolId> {
        let db = self.db;
        if !qualified {
            let r = db.reference(site);
            let class = self.ty_at(site.file, r.owner(), "Class", r.at.start);
            if class.name != "Class"
                || self
                    .class(&class)
                    .is_some_and(|id| db.fqn(id) != "java.lang.Class")
            {
                return None;
            }
        }
        let id = match db.types_named(binary) {
            [id] => *id,
            [] if binary.contains('$') => {
                let [id] = db.types_named(&binary.replace('$', ".")) else {
                    return None;
                };
                *id
            }
            _ => return None,
        };
        (db.binary_name(id) == binary).then_some(id)
    }

    pub(super) fn lookup_class(&self, site: RefId) -> Option<Resolved> {
        let db = self.db;
        let LookupSite::Class {
            binary,
            qualified,
            levels,
        } = db.unit(site.file).lookup_site(site.local)?
        else {
            return None;
        };
        let mut id = self.loaded_class(site, *qualified, binary)?;
        for _ in 0..*levels {
            id = db.owner_type(id)?;
        }
        (db.symbol(id).name == db.reference(site).name.as_str())
            .then(|| Resolved::bound(id, Ty::named("String")))
    }

    pub(super) fn lookup_method(&mut self, site: RefId, strict: bool) -> Resolved {
        let db = self.db;
        let r = db.reference(site);
        let Some(LookupSite::Method(lookup)) = db.unit(site.file).lookup_site(site.local) else {
            return Resolved::default();
        };
        let ty = match &lookup.class {
            LookupClass::Literal(raw) => self.ty_at(site.file, r.owner(), raw, r.at.start),
            LookupClass::ForName { owner, binary } => {
                let Some(id) = self.loaded_class(site, owner == "java.lang.Class", binary) else {
                    return Resolved::default();
                };
                Ty::named(db.fqn(id))
            }
        };
        let (declared, parameters) = match &lookup.factory {
            MethodFactory::Class {
                declared,
                parameters,
            } => (*declared, parameters),
            MethodFactory::Handle { call, signature } => {
                return self.handle_method(site, strict, &ty, *call, signature.as_ref());
            }
        };
        let parents = self.lineage(&ty);
        if parents.is_empty() {
            return Resolved::default();
        }
        let args = parameters.as_ref().and_then(|args| {
            args.iter()
                .map(|p| self.lookup_parameter(site, p))
                .collect::<Option<Vec<_>>>()
        });
        let mut candidates = Vec::new();
        for &id in db.named(&r.name) {
            let method = db.symbol(id);
            if method.kind != Kind::Method {
                continue;
            }
            let Some(owner) = db.owner_type(id) else {
                continue;
            };
            let Some((_, _, rank)) = parents.iter().find(|(base, _, _)| *base == owner) else {
                continue;
            };
            if declared && *rank != 0 {
                continue;
            }
            let interface = matches!(db.symbol(owner).kind, Kind::Interface | Kind::Annotation);
            if (strict
                && method.has_flag("private")
                && !db.in_private_scope(site.file, db.reference(site).owner(), id))
                || (!strict && !declared && !method.has_flag("public") && !interface)
                || (*rank > 0 && interface && method.has_flag("static"))
            {
                continue;
            }
            let exact = args.as_ref().is_some_and(|actual| {
                actual.len() == method.params.len() && *actual == self.erased_parameters(id)
            });
            if exact || strict || args.is_none() {
                candidates.push((!exact, *rank, id));
            }
        }
        candidates.sort_unstable();
        let Some(&(loose, rank, id)) = candidates.first() else {
            return Resolved::default();
        };
        if (loose && !strict)
            || candidates
                .get(1)
                .is_some_and(|&(other, level, _)| loose || (!other && level == rank))
        {
            return Resolved {
                ambiguous: candidates
                    .into_iter()
                    .take_while(|&(other, level, _)| loose || (!other && level == rank))
                    .map(|(_, _, id)| id)
                    .collect(),
                ..Resolved::default()
            };
        }
        Resolved::bound(id, Ty::named("String"))
    }
}
