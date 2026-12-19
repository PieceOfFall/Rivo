//! The strict Java tree displays a method with the class's name under
//! the same path as a constructor. Only the presentation layer shares this
//! identity. The resolver and enhanced mode retain the real declarations.
use super::{Resolver, Snapshot, SymbolId};
use crate::resolve::Ty;
use rivo_syntax::{Kind, Lang};

impl Snapshot {
    pub(in crate::resolve) fn named_like_owner(&self, id: SymbolId) -> Option<SymbolId> {
        let s = self.symbol(id);
        if s.kind != Kind::Method || self.unit(id.file).lang != Lang::Java {
            return None;
        }
        self.owner_type(id)
            .filter(|&owner| self.symbol(owner).name == s.name)
    }

    pub(in crate::resolve) fn call_identity(&self, id: SymbolId, strict: bool) -> SymbolId {
        if self.symbol(id).kind == Kind::Constructor {
            self.owner_type(id).unwrap_or(id)
        } else if strict {
            self.named_like_owner(id).unwrap_or(id)
        } else {
            id
        }
    }

    /// Qualified names are absent both on local classes and on classes
    /// declared within them. Anonymous classes have their own display name.
    fn local_named_class(&self, id: SymbolId) -> bool {
        let unit = self.unit(id.file);
        let symbol = self.symbol(id);
        unit.lang == Lang::Java
            && symbol.kind.is_type()
            && !symbol.is_anonymous()
            && (unit.is_local_type(id.local) || !self.has_callable_name(id))
    }

    pub(in crate::resolve) fn initializer_signature(&self, id: SymbolId) -> String {
        let symbol = self.symbol(id);
        if self.local_named_class(id)
            && let Some(local) = symbol.owner
        {
            let parent = SymbolId {
                file: id.file,
                local,
            };
            let owner = self.symbol(parent);
            let name = if owner.kind.callable() {
                self.display_signature(parent, true)
            } else {
                owner.name.clone()
            };
            return format!("{name}.{}", symbol.name);
        }
        self.fqn(id)
    }

    pub(in crate::resolve) fn tree_signature(&self, id: SymbolId, strict: bool) -> String {
        let symbol = self.symbol(id);
        if strict && self.local_named_class(id) {
            // An implicit constructor is represented by the class itself.
            return format!("{}.{}", symbol.name, self.display_signature(id, strict));
        }
        if strict
            && let Some(owner) = self.owner_type(id)
            && self.local_named_class(owner)
        {
            let class = &self.symbol(owner).name;
            return match symbol.kind {
                Kind::Field | Kind::Constant => format!("{class}.{}", symbol.name),
                _ => format!("{class}.{}", self.display_signature(id, strict)),
            };
        }
        let field = matches!(symbol.kind, Kind::Field | Kind::Constant);
        if strict && let Some(owner) = self.owner_type(id) {
            let class = self.symbol(owner);
            if class.is_anonymous()
                && let Some(parent) = class.parents.first()
            {
                let base = parent.split('<').next().unwrap_or(parent).trim();
                let short = if field {
                    symbol.name.clone()
                } else {
                    self.display_signature(id, strict)
                };
                return format!("anonymous {}.{short}", self.call_type(id, base, strict));
            }
        }
        if field {
            return self.fqn(id);
        }
        let short = self.display_signature(id, strict);
        let owner = self.fqn(self.call_identity(id, strict));
        // The qualified name of a top-level constructor in the unnamed
        // package has no package prefix. IDEA retains the repeated name.
        if strict
            && symbol.kind == Kind::Constructor
            && self.unit(id.file).lang == Lang::Java
            && !owner.contains('.')
        {
            return format!("{owner}.{short}");
        }
        owner + &short[symbol.name.len()..]
    }
}

impl Resolver<'_> {
    pub(in crate::resolve) fn call_parameters(&self, id: SymbolId) -> Vec<Ty> {
        let s = self.db.symbol(id);
        s.params
            .iter()
            .map(|p| self.ty(id.file, s.owner, &p.ty, &Default::default()))
            .collect()
    }
}
