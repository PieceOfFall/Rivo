//! A search hit, a call hierarchy target and a displayed tree node have
//! different identities. Keep the provider spelling until after matching.
use super::{Element, Resolver, Snapshot, SymbolId, variants::Requested};
use rivo_syntax::{Kind, Lang};

impl Resolver<'_> {
    pub(super) fn provider_parameters(&self, id: SymbolId) -> String {
        let mut text = String::from("(");
        for (i, param) in self.db.symbol(id).params.iter().enumerate() {
            if i != 0 {
                text.push_str(", ");
            }
            if self.db.unit(id.file).lang == Lang::Java {
                text.push_str(&self.canonical_type(id, &param.ty));
            } else {
                text.push_str(&self.java_type_text(id, &param.ty));
            }
        }
        text.push(')');
        text
    }

    fn provider_name(&self, id: SymbolId) -> String {
        let db = self.db;
        let symbol = db.symbol(id);
        let owner = if symbol.kind.is_type() {
            id
        } else if let Some(owner) = db.owner_type(id) {
            owner
        } else {
            return db.fqn(id);
        };
        let class = db.symbol(owner);
        let prefix = if class.is_anonymous() {
            class.parents.first().map(|base| {
                let name = self.type_name(owner, base);
                if !name.contains('.')
                    && rivo_java_se::is_platform_type(&format!("java.lang.{name}"))
                {
                    return format!("java.lang.{name}");
                }
                name
            })
        } else if db.has_callable_name(owner) && !db.unit(id.file).is_local_type(owner.local) {
            Some(db.fqn(owner))
        } else {
            None
        };
        let mut key = match prefix {
            Some(prefix) if !prefix.is_empty() => format!("{prefix}#{}", symbol.name),
            _ => symbol.name.clone(),
        };
        // MethodSignatureUtil.getOverloads uses declared methods only.
        // A light constructor is absent from the containing class's methods.
        if db
            .named(&symbol.name)
            .iter()
            .filter(|other| {
                other.file == owner.file && {
                    let method = db.symbol(**other);
                    method.kind.callable() && method.owner == Some(owner.local)
                }
            })
            .nth(1)
            .is_some()
        {
            key.push_str(&self.provider_parameters(id));
        }
        key
    }

    pub(super) fn names(&self, id: SymbolId, request: &Requested) -> (String, bool) {
        let db = self.db;
        let symbol = db.symbol(id);
        let signature = db.tree_signature(id, true);
        let key = if db.unit(id.file).lang == Lang::Java {
            self.provider_name(id)
        } else {
            db.fqn(id) + &self.provider_parameters(id)
        };
        let parent = super::variants::head(&signature);
        let exact = request.matches(&signature)
            || request.matches(&key)
            || request.matches(&symbol.name)
            || request.matches(parent)
            || request.matches(&db.display_signature(id, true))
            || request.matches(&format!("{parent}.{}", symbol.name));
        (key, exact)
    }
}

impl Snapshot {
    pub(crate) fn anonymous_method(&self, id: SymbolId) -> Option<SymbolId> {
        if self.symbol(id).kind != Kind::Method {
            return None;
        }
        self.owner_type(id)
            .filter(|&class| self.symbol(class).is_anonymous())
    }

    /// Mapping a type to a light constructor precedes callability checks.
    /// A compiled class, even one with sources attached, gets no light target.
    pub(super) fn hierarchy_target(&self, element: Element) -> Option<SymbolId> {
        let id = match element {
            Element::Parameter(method, _) => return Some(method),
            Element::Declaration(id) => id,
        };
        let symbol = self.symbol(id);
        match symbol.kind {
            Kind::Method | Kind::Constructor => Some(id),
            Kind::Class | Kind::Enum | Kind::Record
                if !symbol.is_anonymous()
                    && !self.path(id.file).contains("!/")
                    && self.constructors(id) == [id] =>
            {
                Some(id)
            }
            Kind::Field | Kind::Constant => None,
            _ => {
                let mut current = id;
                while let Some(parent) = self.symbol(current).owner.filter(|&p| p < current.local) {
                    current.local = parent;
                    if self.symbol(current).kind.callable() {
                        return Some(current);
                    }
                }
                None
            }
        }
    }
}
