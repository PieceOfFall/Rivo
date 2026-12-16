//! Update only mapped property segments. Rebuild the mapper graph over the
//! planned snapshot before any file or generated member can change on disk.
use crate::{Session, Stop};
use anyhow::Result;
use rivo_framework::mapstruct::Mappings;
use rivo_java::{Definition, Snapshot};
use rivo_syntax::Kind;

impl Session<'_> {
    pub(crate) fn mapstruct_links(&mut self, targets: &[Definition], new: &str) -> Result<()> {
        let db = self.resolver.db;
        if targets
            .iter()
            .all(|d| d.parameter.is_none() && db.symbol(d.symbol).kind == Kind::Local)
        {
            return Ok(());
        }
        let mappings = match self.mappings.take() {
            Some(known) => known,
            None => Mappings::collect(db, self.budget)?,
        };
        for &d in targets {
            for (method, step, _) in mappings.links(d) {
                self.budget.check()?;
                let file = db.path(method.file);
                let Some(property) = step.renamed(db, new) else {
                    return Err(Stop::conflict(
                        file,
                        format!(
                            "The new name would remove MapStruct property '{}'.",
                            step.name
                        ),
                    )
                    .into());
                };
                if property == step.name {
                    continue;
                }
                let Some(range) = &step.range else {
                    return Err(Stop::conflict(file,format!("MapStruct property '{}' is implicit in {}. Declare source and target explicitly first.",
                        step.name,db.signature(method))).into());
                };
                self.edit(method.file, range.clone(), &step.name, &property, true)?;
            }
        }
        self.mappings = Some(mappings);
        Ok(())
    }

    pub(crate) fn verify_mapstruct(&self, overlay: &Snapshot) -> Result<()> {
        if let Some(before) = &self.mappings
            && !before.same_bindings(&Mappings::collect(overlay, self.budget)?)
        {
            let path = self.edits.keys().next().map_or("", String::as_str);
            return Err(Stop::conflict(path,
                "The proposed rename changes a MapStruct property binding. Make the mapping explicit before renaming.").into());
        }
        Ok(())
    }
}
