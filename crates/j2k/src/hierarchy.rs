//! Visibility needs the pre-edit project, not just the selected file.
//! Body-only edits can shift method offsets. Within each top-level class
//! we match the ordered declarations again on the second rendering pass.
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::{Kind, UseKind};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default, Clone, Copy)]
pub(super) struct Dispatch {
    pub open: bool,
    pub overrides: bool,
}

#[derive(Default)]
pub(super) struct Class {
    pub inherited: bool,
    pub referenced: bool,
    pub methods: Vec<(String, Dispatch)>,
}

pub(super) struct Layout {
    pub classes: BTreeMap<String, Class>,
    pub has_imports: bool,
    pub builtin_math: bool,
}

pub(super) fn analyze(
    db: &Snapshot,
    files: &[u32],
    budget: &Budget,
) -> Result<BTreeMap<u32, Layout>> {
    let mut by_file = BTreeMap::new();
    let mut targets = BTreeSet::new();
    for &file in files {
        for (local, s) in db.unit(file).symbols.iter().enumerate() {
            if s.kind == Kind::Class && s.owner.is_none() {
                targets.insert(db.fqn(SymbolId {
                    file,
                    local: local as u32,
                }));
            }
        }
    }
    let resolver = Resolver::new(db);
    let mut inherited = BTreeSet::new();
    let mut imports = BTreeSet::new();
    // Look at unselected Java and Kotlin files too. A subclass need not
    // mention any inherited method in order to require an open class.
    for (i, src) in db.files.iter().enumerate() {
        budget.check()?;
        for import in &src.unit.imports {
            if let Some((parent, _)) = import.path.rsplit_once('.')
                && targets.contains(parent)
            {
                imports.insert(parent.to_owned());
            }
        }
        for (local, s) in src.unit.symbols.iter().enumerate() {
            if !s.kind.is_type() || s.parents.is_empty() {
                continue;
            }
            if local % 256 == 0 {
                budget.check()?;
            }
            let context = SymbolId {
                file: i as u32,
                local: local as u32,
            };
            for parent in &s.parents {
                let name = resolver.type_name(context, parent);
                if targets.contains(&name) {
                    inherited.insert(name);
                }
            }
        }
    }
    for &file in files {
        let unit = db.unit(file);
        let mut layout = Layout {
            classes: BTreeMap::new(),
            has_imports: !unit.imports.is_empty(),
            builtin_math: db.types_named("Math").is_empty()
                && !unit.symbols.iter().any(|s| s.name == "Math"),
        };
        for (local, s) in unit.symbols.iter().enumerate() {
            if s.kind != Kind::Class || s.owner.is_some() {
                continue;
            }
            budget.check()?;
            let id = SymbolId {
                file,
                local: local as u32,
            };
            layout.builtin_math &= matches!(
                resolver.type_name(id, "Math").as_str(),
                "Math" | "java.lang.Math"
            );
            let name = db.fqn(id);
            let mut class = Class {
                inherited: inherited.contains(&name),
                // Any possible use as a JVM type is sufficient to keep the
                // constructor and companion. This includes unresolved calls.
                referenced: imports.contains(&name)
                    || db.references_named(&s.name).iter().any(|&r| {
                        r.file != file
                            || matches!(
                                db.reference(r).kind,
                                UseKind::New | UseKind::MethodRef | UseKind::Type
                            )
                    }),
                ..Default::default()
            };
            let mut methods = unit
                .symbols
                .iter()
                .enumerate()
                .filter(|(_, m)| m.kind == Kind::Method && m.owner == Some(id.local))
                .collect::<Vec<_>>();
            methods.sort_unstable_by_key(|(_, m)| m.at.start);
            for (index, m) in methods {
                let mut dispatch = Dispatch::default();
                if (class.inherited || !s.parents.is_empty())
                    && !m.has_flag("private")
                    && !m.has_flag("static")
                {
                    let method = SymbolId {
                        file,
                        local: index as u32,
                    };
                    for (n, &other) in db.named(&m.name).iter().enumerate() {
                        if n % 128 == 0 {
                            budget.check()?;
                        }
                        if class.inherited {
                            dispatch.open |= resolver.overrides(other, method);
                        }
                        if !s.parents.is_empty() {
                            dispatch.overrides |= resolver.overrides(method, other);
                        }
                    }
                }
                class.methods.push((m.name.clone(), dispatch));
            }
            layout.classes.insert(s.name.clone(), class);
        }
        by_file.insert(file, layout);
    }
    Ok(by_file)
}
