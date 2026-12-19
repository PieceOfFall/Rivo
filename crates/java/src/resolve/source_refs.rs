//! References that resolve to declarations without invoking them. A static
//! import denotes a set of members, not the overload chosen at a call site.
use super::{Resolver, Ty};
use crate::{SymbolId, index::SourceRefKind};
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{Import, Kind};

impl Resolver<'_> {
    /// An inspection that already visited local expressions ignores the
    /// current file for the global search. Other inspections visit all sites.
    pub fn has_non_call_usage(
        &self,
        target: SymbolId,
        local_checked: bool,
        mut search_injections: impl FnMut() -> Result<bool>,
        scope: Option<&[String]>,
        budget: &Budget,
    ) -> Result<bool> {
        let db = self.db;
        let symbol = db.symbol(target);
        for (n, site) in db.source_refs_named(&symbol.name).iter().enumerate() {
            if n.is_multiple_of(64) {
                budget.check()?;
            }
            let local = target.file == site.file;
            if (!local && symbol.has_flag("private"))
                || scope.is_some_and(|dirs| !dirs.iter().any(|d| db.path(site.file).starts_with(d)))
            {
                continue;
            }
            let unit = db.unit(site.file);
            match site.kind {
                SourceRefKind::SuperType(_) => continue,
                SourceRefKind::Javadoc(index) => {
                    let reference = &unit.doc_references[index as usize];
                    if reference.is_java_snippet {
                        if (!local
                            || !local_checked
                            || !symbol.has_flag("private") && search_injections()?)
                            && self.snippet_uses(site.file, reference, target, budget)?
                        {
                            return Ok(true);
                        }
                        continue;
                    }
                    // LocalRefUseInfo visits class references but not the
                    // method-or-field reference inside a documentation tag.
                    if local && local_checked && !symbol.kind.is_type() {
                        continue;
                    }
                    if self.doc_references(site.file, reference, target, budget)? {
                        return Ok(true);
                    }
                }
                SourceRefKind::Import(index) => {
                    if local && local_checked {
                        continue;
                    }
                    if self.import_references(&unit.imports[index as usize], target, budget)? {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    fn import_references(
        &self,
        import: &Import,
        target: SymbolId,
        budget: &Budget) -> Result<bool> {
        let db = self.db;
        let symbol = db.symbol(target);
        // Each qualified component of an import is itself a type reference
        // if it resolves to a class. A package or a star is not a member.
        let path = import.path.as_str();
        if symbol.kind.is_type() {
            let fqn = db.fqn(target);
            if (path == fqn
                || path
                    .strip_prefix(&fqn)
                    .is_some_and(|tail| tail.starts_with('.')))
                && db.types_named(&fqn) == [target]
            {
                return Ok(true);
            }
        }
        let Some((qualifier, name)) = path.rsplit_once('.') else {
            return Ok(false);
        };
        if !import.is_static || name != symbol.name {
            return Ok(false);
        }
        let Some(owner) = db.owner_type(target) else {
            return Ok(false);
        };
        let interface = matches!(db.symbol(owner).kind, Kind::Interface | Kind::Annotation);
        if !symbol.has_flag("static")
            && !matches!(
                symbol.kind,
                Kind::Interface | Kind::Enum | Kind::Constant | Kind::Annotation | Kind::Record
            )
            && !(interface && (symbol.kind == Kind::Field || symbol.kind.is_type()))
        {
            return Ok(false);
        }
        let ty = Ty::named(qualifier);
        let Some(class) = self.class(&ty) else {
            return Ok(false);
        };
        if class == owner {
            return Ok(true);
        }
        if symbol.kind == Kind::Method && interface {
            return Ok(false);
        }
        let lineage = self.lineage(&ty);
        if !lineage.iter().any(|&(id, _, _)| id == owner) {
            return Ok(false);
        }
        // StaticImportResolveProcessor keeps methods independently of field
        // and type domination, including the same signature on a superclass.
        if symbol.kind == Kind::Method {
            return Ok(true);
        }
        for (i, &other) in db.named(name).iter().enumerate() {
            if i.is_multiple_of(64) {
                budget.check()?;
            }
            let kind = db.symbol(other).kind;
            if (kind.is_type() && symbol.kind.is_type()
                || matches!(
                    kind,
                    Kind::Field | Kind::Constant
                ) && matches!(symbol.kind, Kind::Field | Kind::Constant))
                && let Some(derived) = db.owner_type(other)
                && derived != owner
                && lineage.iter().any(|&(id, _, _)| id == derived)
                && self.lineage(
                    &self.declaration_type(derived)
                ).iter().any(|&(id, _, _)| id == owner)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
