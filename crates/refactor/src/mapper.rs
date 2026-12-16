use crate::{Session, Stop, edits::FileEdits};
use anyhow::{Context, Result};
use rivo_core::slash;
use rivo_framework::mybatis::{BindingKind, Mapper};
use rivo_java::Definition;
use rivo_syntax::Kind;

impl Session<'_> {
    pub(crate) fn mapper_links(&mut self, targets: &[Definition], new: &str) -> Result<()> {
        let db = self.resolver.db;
        let targets: Vec<_> = targets
            .iter()
            .filter(|d| d.parameter.is_none())
            .map(|d| d.symbol)
            .filter(|&id| {
                db.symbol(id).kind.is_type()
                    || matches!(db.symbol(id).kind, Kind::Method | Kind::Field)
            })
            .collect();
        if targets.is_empty() {
            return Ok(());
        }
        for path in self.project.files(false, self.budget)? {
            if path.extension().is_none_or(|e| e != "xml") {
                continue;
            }
            self.budget.check()?;
            let raw = self.project.text(&path)?;
            if !raw.contains("<mapper")
                || !targets.iter().any(|&id| raw.contains(&db.symbol(id).name))
            {
                continue;
            }
            let name = slash(&path);
            let Some(mapper) = Mapper::parse(&raw, self.budget)
                .with_context(|| format!("Cannot safely inspect mapper {name}"))?
            else {
                continue;
            };
            let mut edits = vec![];
            for &id in &targets {
                let sym = db.symbol(id);
                let old = &sym.name;
                let fqn = db.fqn(id);
                if sym.kind == Kind::Method
                    && let Some(owner) = db.owner_type(id)
                {
                    let class = db.fqn(owner);
                    for link in mapper.method_links(&class, old) {
                        if db
                            .named(old)
                            .iter()
                            .filter(|&&other| {
                                db.owner_type(other) == Some(owner)
                                    && db.symbol(other).kind == Kind::Method
                            })
                            .count()
                            > 1
                        {
                            return Err(Stop::conflict(
                                &name,
                                "Overloaded mapper statement cannot be uniquely bound.",
                            )
                            .into());
                        }
                        if mapper
                            .method_links(&class, new)
                            .any(|b| b.kind == BindingKind::Statement)
                        {
                            return Err(Stop::conflict(
                                &name,
                                format!("Mapper statement '{new}' already exists."),
                            )
                            .into());
                        }
                        edits.push((link.value.range.end - old.len()..link.value.range.end, old));
                    }
                } else if sym.kind.is_type() {
                    if mapper.namespace.text == fqn {
                        edits.push((
                            mapper.namespace.range.end - old.len()..mapper.namespace.range.end,
                            old,
                        ));
                    }
                    for binding in &mapper.bindings {
                        let value = &binding.value;
                        if value.text == fqn
                            && matches!(
                                binding.kind,
                                BindingKind::ResultType | BindingKind::ParameterType
                            )
                            || binding.kind == BindingKind::NestedSelect
                                && value
                                    .text
                                    .strip_prefix(&fqn)
                                    .is_some_and(|tail| tail.starts_with('.'))
                        {
                            let end = value.range.start + fqn.len();
                            edits.push((end - old.len()..end, old));
                        } else if matches!(
                            binding.kind,
                            BindingKind::ResultType | BindingKind::ParameterType
                        ) && value.text == *old
                            && db
                                .named(old)
                                .iter()
                                .filter(|&&other| db.symbol(other).kind.is_type())
                                .count()
                                == 1
                        {
                            edits.push((value.range.clone(), old));
                        }
                    }
                } else if sym.kind == Kind::Field
                    && let Some(owner) = db.owner_type(id)
                {
                    let full = db.fqn(owner);
                    let simple = &db.symbol(owner).name;
                    for b in &mapper.bindings {
                        if b.kind != BindingKind::Property || b.value.text != *old {
                            continue;
                        }
                        if let Some(owner) = &b.owner
                            && (owner == &full
                                || (owner == simple
                                    && db
                                        .named(simple)
                                        .iter()
                                        .filter(|&&other| db.symbol(other).kind.is_type())
                                        .count()
                                        == 1))
                        {
                            edits.push((b.value.range.clone(), old));
                        }
                    }
                }
            }
            if !edits.is_empty() {
                let update = self
                    .edits
                    .entry(name)
                    .or_insert_with(|| FileEdits::new(raw, crate::edits::Source::Mapper));
                for (range, old) in edits {
                    update.replace(range, old, new, true)?;
                }
            }
        }
        Ok(())
    }
}
