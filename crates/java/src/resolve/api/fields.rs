//! Project a Java SE field through its declaring type and selected release.
//! A type alone is never a navigable source definition.
use super::super::{Resolved, Resolver, Ty, functional::platform};
use crate::RefId;
use rivo_syntax::{Expr, Reference, UseKind};

impl Resolver<'_> {
    fn field_view(
        &self,
        ty: &Ty,
        name: &str,
        release: Option<u16>,
    ) -> Option<(platform::View, bool)> {
        if ty.dims != 0 || ty.unknown() || ty.primitive() || !self.platform_type(ty) {
            return None;
        }
        let mut selected = None;
        let mut limit = usize::MAX;
        for view in platform::member_views(ty, release) {
            if view.level > limit {
                break;
            }
            if let Some(is_static) = view.decl.field_is_static(name) {
                if selected.is_some() {
                    return None;
                }
                limit = view.level;
                selected = Some((view, is_static));
            }
        }
        selected
    }

    pub fn api_field(&mut self, id: RefId, sdk: Option<u16>) -> Option<(String, bool)> {
        let r = self.db.reference(id);
        if r.kind != UseKind::Value || r.receiver == Expr::Unqualified {
            return None;
        }
        let ty = self.receiver(id.file, r);
        let (view, is_static) = self.field_view(&ty, &r.name, self.db.release(id.file).or(sdk))?;
        Some((view.name, is_static))
    }

    pub(in crate::resolve) fn field_result(
        &self,
        ty: &Ty,
        name: &str,
        release: Option<u16>,
    ) -> Option<Ty> {
        let (view, _) = self.field_view(ty, name, release)?;
        platform::expand(&view.decl.field_type(name)?, &view.args)
    }

    // A single static import takes precedence over an on-demand import.
    // Keep different owners ambiguous even when their field types coincide.
    pub(in crate::resolve) fn imported_field(&self, file: u32, r: &Reference) -> Option<Resolved> {
        let db = self.db;
        let imports = &db.unit(file).imports;
        for item in [r.name.as_str(), "*"] {
            let mut selected: Option<(String, Resolved)> = None;
            for (owner, _) in imports
                .iter()
                .filter(|i| i.is_static)
                .filter_map(|i| i.path.rsplit_once('.'))
                .filter(|(_, name)| *name == item)
            {
                let ty = Ty::named(owner);
                let member = self.member(file, &ty, r, &[]);
                let (declaring, result) = if let Some(d) = member.def {
                    let symbol = db.symbol(d.symbol);
                    let Some(parent) = db.owner_type(d.symbol) else {
                        continue;
                    };
                    if !symbol.has_flag("static")
                        && db.symbol(parent).kind != rivo_syntax::Kind::Interface
                        && symbol.kind != rivo_syntax::Kind::Constant
                        && !symbol.kind.is_type()
                    {
                        continue;
                    }
                    (db.fqn(parent), member)
                } else if let Some((view, true)) = self.field_view(&ty, &r.name, db.release(file)) {
                    let field = platform::expand(&view.decl.field_type(&r.name)?, &view.args)?;
                    (view.name, Resolved::inferred(field))
                } else {
                    continue;
                };
                if selected
                    .as_ref()
                    .is_some_and(|(prior, _)| prior != &declaring)
                {
                    return Some(Resolved::default());
                }
                selected = Some((declaring, result));
            }
            if let Some((_, result)) = selected {
                return Some(result);
            }
        }
        None
    }
}
