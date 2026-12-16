//! Verify declaration identity, parameter numbering, dispatch and pre-existing
//! overload calls, including calls in files with no proposed edits.
use super::{Analysis, render::Edit};
use crate::Stop;
use anyhow::Result;
use rivo_java::{RefId, Resolver, Snapshot, SymbolId};
use rivo_syntax::Kind;
use std::collections::BTreeMap;

impl Analysis<'_> {
    pub fn verify(
        &mut self,
        overlay: &Snapshot,
        edits: &BTreeMap<u32, Edit>,
        name: &str,
    ) -> Result<()> {
        let db = self.resolver.db;
        let mut after = Resolver::new(overlay);
        for &method in &self.family {
            self.budget.check()?;
            for &other in overlay.named(name) {
                if other != method
                    && overlay.symbol(other).kind == Kind::Method
                    && overlay.owner_type(method) == overlay.owner_type(other)
                    && after.erased_parameters(method) == after.erased_parameters(other)
                {
                    return Err(Stop::new(
                        "signature_collision",
                        format!(
                            "{} would collide with an existing overload.",
                            overlay.signature(method)
                        ),
                    )
                    .at(db.path(method.file), db.symbol(method).at)
                    .into());
                }
            }
        }
        if let Some(&base) = self.family.first()
            && !after
                .method_family(base, self.budget)?
                .into_iter()
                .eq(self.family.iter().copied())
        {
            return Err(Stop::new(
                "changed_hierarchy",
                "This change adds or removes an override relationship.",
            )
            .into());
        }
        for (&file, edit) in edits {
            self.budget.check()?;
            let before = db.unit(file);
            let next = overlay.unit(file);
            if !next.diagnostics.is_empty()
                || before.symbols.len() != next.symbols.len()
                || before
                    .symbols
                    .iter()
                    .zip(&next.symbols)
                    .enumerate()
                    .any(|(local, (a, b))| {
                        let count = if self.family.contains(&SymbolId {
                            file,
                            local: local as u32,
                        }) {
                            self.layout.slots.len()
                        } else {
                            a.params.len()
                        };
                        a.name != b.name
                            || a.kind != b.kind
                            || a.owner != b.owner
                            || b.params.len() != count
                    })
            {
                return Err(Stop::new(
                    "invalid_syntax",
                    format!("Could not verify edited declarations in {}.", db.path(file)),
                )
                .into());
            }
            for (n, r) in before.refs.iter().enumerate() {
                if n % 128 == 0 {
                    self.budget.check()?;
                }
                if let Some(next) = edit.offset(r.at.start) {
                    self.check_reference(
                        &mut after,
                        RefId {
                            file,
                            local: n as u32,
                        },
                        next,
                    )?;
                }
            }
        }
        for &id in db.references_named(name) {
            self.budget.check()?;
            if !edits.contains_key(&id.file) {
                self.check_reference(&mut after, id, db.reference(id).at.start)?;
            }
        }
        Ok(())
    }

    fn check_reference(&mut self, after: &mut Resolver<'_>, id: RefId, offset: u32) -> Result<()> {
        let db = self.resolver.db;
        let r = db.reference(id);
        let changed = || {
            Stop::new(
                "changed_binding",
                format!("The target of '{}' would change.", r.name),
            )
            .at(db.path(id.file), r.at)
        };
        let next = after.db.reference_at(id.file, offset).ok_or_else(changed)?;
        let new = after.db.reference(next);
        let mut expected = self.resolver.definition(id);
        if let Some(d) = &mut expected
            && self.family.contains(&d.symbol)
            && let Some(p) = d.parameter
        {
            d.parameter = Some(self.layout.positions[p as usize].ok_or_else(changed)? as u32);
        }
        if new.name != r.name || r.kind != new.kind || after.definition(next) != expected {
            return Err(changed().into());
        }
        Ok(())
    }
}
