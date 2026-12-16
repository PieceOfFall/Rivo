//! Only JVM class and test selectors participate in a source rename.
use crate::{
    Session, Stop,
    edits::{FileEdits, Source},
};
use anyhow::{Result, ensure};
use rivo_core::slash;
use rivo_java::Definition;
use rivo_syntax::Kind;

impl Session<'_> {
    pub(crate) fn launcher_links(&mut self, targets: &[Definition], new: &str) -> Result<()> {
        let db = self.resolver.db;
        let ids = targets
            .iter()
            .filter(|d| d.parameter.is_none())
            .map(|d| d.symbol)
            .filter(|&id| db.symbol(id).kind.is_type() || rivo_run::is_test(db.symbol(id)))
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return Ok(());
        }
        rivo_run::option_links(self.project, self.budget, |path, raw, entry| {
            for &id in &ids {
                let symbol = db.symbol(id);
                let old = &symbol.name;
                let range = if symbol.kind.is_type() {
                    let class = db.binary_name(id);
                    if entry.class != class && entry.class != db.fqn(id) {
                        continue;
                    }
                    ensure!(
                        db.types_named(&db.fqn(id)).len() == 1,
                        "Cannot determine the run configuration's module"
                    );
                    let end = entry.class_range.end;
                    ensure!(end >= old.len(), "Invalid launch target");
                    end - old.len()..end
                } else {
                    let Some((name, range)) = &entry.method else {
                        continue;
                    };
                    let Some(owner) = db.owner_type(id) else {
                        continue;
                    };
                    if *name != old
                        || entry.class != db.binary_name(owner) && entry.class != db.fqn(owner)
                    {
                        continue;
                    }
                    if db.named(old).iter().any(|&other| {
                        db.symbol(other).kind == Kind::Method
                            && db.owner_type(other) == Some(owner)
                            && !ids.contains(&other)
                    }) {
                        return Err(Stop::conflict(
                            &slash(path),
                            "A test configuration also selects another overload.",
                        )
                        .into());
                    }
                    range.clone()
                };
                let update = self
                    .edits
                    .entry(slash(path))
                    .or_insert_with(|| FileEdits::new(raw.to_owned(), Source::Launcher));
                update.replace(range, old, new, true)?;
            }
            Ok(())
        })
    }
}
