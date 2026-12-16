use crate::{Session, Stop};
use anyhow::{Context, Result};
use rivo_java::{Definition, SymbolId};
use rivo_syntax::{Kind, Lang, UseKind};
use std::path::Path;

impl Session<'_> {
    pub(crate) fn collect(&mut self, d: Definition, new: &str) -> Result<()> {
        let db = self.resolver.db;
        let id = d.symbol;
        let s = db.symbol(id);
        let old = db.definition_name(d);
        let file = id.file;
        let key = if d.parameter.is_some() || s.kind == Kind::Local {
            format!(
                "local:{}:{}:{new}",
                file,
                if d.parameter.is_some() {
                    id.local
                } else {
                    s.owner.unwrap_or(id.local)
                }
            )
        } else {
            let fqn = db.fqn(id);
            let suffix = &db.signature(id)[fqn.len()..];
            format!(
                "{:?}:{}{new}{suffix}",
                s.kind,
                &fqn[..fqn.len() - s.name.len()]
            )
        };
        if let Some(other) = self.destinations.insert(key, d)
            && other != d
        {
            return Err(Stop::conflict(
                db.path(file),
                format!("Multiple operations introduce '{new}' in the same scope."),
            )
            .into());
        }
        self.edit(file, db.definition_span(d).range(), old, new, false)?;
        let usages = self.resolver.usages(d, self.budget)?;
        if let Some(&ambiguous) = usages.ambiguous.first() {
            let r = db.reference(ambiguous);
            return Err(Stop::conflict(
                db.path(ambiguous.file),
                format!(
                    "Cannot disambiguate '{}' at {}:{}.",
                    r.name, r.at.line, r.at.column
                ),
            )
            .into());
        }
        let generated = crate::generated::rename_methods(db, id, new)?;
        for reference in usages.references {
            let r = db.reference(reference);
            let replacement =
                if s.kind == Kind::Field && matches!(r.kind, UseKind::Call | UseKind::MethodRef) {
                    generated
                        .get(r.name.as_str())
                        .context("Cannot verify generated field accessor")?
                        .clone()
                } else if r.name == old {
                    new.to_owned()
                } else {
                    return Err(Stop::conflict(
                        db.path(reference.file),
                        format!("Cannot safely rename the alias '{}'.", r.name),
                    )
                    .into());
                };
            self.edit(reference.file, r.at.range(), &r.name, &replacement, true)?;
        }
        if d.parameter.is_some() {
            return Ok(());
        }
        if s.kind.is_type() {
            for ctor in &db.unit(file).symbols {
                if ctor.kind == Kind::Constructor && ctor.owner == Some(id.local) {
                    self.edit(file, ctor.at.range(), old, new, false)?;
                }
            }
            let path = Path::new(db.path(file));
            if s.owner.is_none() && path.file_stem().and_then(|n| n.to_str()) == Some(old) {
                let extension = path
                    .extension()
                    .and_then(|n| n.to_str())
                    .context("Missing extension")?;
                let dest = rivo_core::slash(&path.with_file_name(format!("{new}.{extension}")));
                if self.project.snapshot(&dest)?.is_some() {
                    return Err(Stop::conflict(
                        db.path(file),
                        format!("Destination {dest} already exists."),
                    )
                    .into());
                }
                self.move_to.insert(db.path(file).into(), dest);
            }
        }
        if s.kind.is_type()
            || s.has_flag("static")
            || db.unit(file).lang == Lang::Kotlin && s.owner.is_none()
        {
            self.imports(id, new)?;
        }
        Ok(())
    }

    fn imports(&mut self, id: SymbolId, new: &str) -> Result<()> {
        let db = self.resolver.db;
        let fqn = db.fqn(id);
        let old = &db.symbol(id).name;
        for (n, source) in db.files.iter().enumerate() {
            if n % 256 == 0 {
                self.budget.check()?;
            }
            for import in &source.unit.imports {
                if import.path != fqn
                    && !(db.symbol(id).kind.is_type()
                        && import
                            .path
                            .strip_prefix(&fqn)
                            .is_some_and(|s| s.starts_with('.')))
                {
                    continue;
                }
                if import.is_static
                    && db.symbol(id).kind == Kind::Method
                    && db.named(old).iter().filter(|&&k| db.fqn(k) == fqn).count() > 1
                {
                    return Err(Stop::conflict(&source.path,"A static import is shared by overloaded declarations. Qualify calls before renaming.").into());
                }
                let end = import.at.start as usize + fqn.len();
                self.edit(n as u32, end - old.len()..end, old, new, true)?;
            }
        }
        Ok(())
    }

    pub(crate) fn related_names(&mut self, d: Definition, new: &str) -> Result<()> {
        let db = self.resolver.db;
        let s = db.symbol(d.symbol);
        if d.parameter.is_some() || !s.kind.is_type() {
            return Ok(());
        }
        let old_name = decapitalize(&s.name);
        let new_name = decapitalize(new);
        if old_name == s.name || old_name == new_name {
            return Ok(());
        }
        for (file, source) in db.files.iter().enumerate() {
            if file % 64 == 0 {
                self.budget.check()?;
            }
            for (local, member) in source.unit.symbols.iter().enumerate() {
                if !matches!(member.kind, Kind::Field | Kind::Local) || member.name != old_name {
                    continue;
                }
                let symbol = SymbolId {
                    file: file as u32,
                    local: local as u32,
                };
                if self.resolver.declared_type(symbol) != Some(d.symbol) {
                    continue;
                }
                let target = symbol.into();
                self.check_collision(target, &new_name)?;
                self.collect(target, &new_name)?;
            }
        }
        Ok(())
    }
}
fn decapitalize(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .map(|c| format!("{}{}", c.to_lowercase(), chars.as_str()))
        .unwrap_or_default()
}
