//! Inspections on API usage. Restrict the expensive binding step to names
//! with a candidate in this file's classpath and then check the exact target.
use crate::{Collector, Severity, suppression};
use anyhow::Result;
use rivo_java::{RefId, Resolver, SymbolId};
use rivo_syntax::{Kind, Symbol, Unit, UseKind};
use std::collections::HashSet;
use tree_sitter::Node;

const DEPRECATED: &str = "Deprecation";
const UTILITY: &str = "InstantiationOfUtilityClass";

fn deprecated(symbol: &Symbol) -> bool {
    symbol
        .annotations
        .iter()
        .any(|a| a.name == "java.lang.Deprecated")
}

fn description(r: &Resolver<'_>, id: SymbolId) -> String {
    let s = r.db.symbol(id);
    let name = if s.kind.is_type() {
        r.db.fqn(id)
    } else if s.kind.callable() {
        let params = s
            .params
            .iter()
            .map(|p| r.java_type_text(id, &p.ty))
            .collect::<Vec<_>>()
            .join(", ");
        format!("{}({params})", s.name)
    } else {
        s.name.clone()
    };
    format!("'{name}' is deprecated")
}

fn utility(unit: &Unit) -> bool {
    let Some((owner, members)) = unit.symbols.split_first() else {
        return false;
    };
    if owner.at.line != 0
        || owner.kind != Kind::Class
        || unit.hidden_instance_members
        || owner.has_flag("abstract")
        || !owner.type_params.is_empty()
        || owner.parents != ["java.lang.Object"]
    {
        return false;
    }
    let mut methods = false;
    for m in members {
        if m.kind == Kind::Constructor {
            if !m.params.is_empty() {
                return false;
            }
        } else if !m.has_flag("static") {
            return false;
        } else {
            methods |= m.kind == Kind::Method;
        }
    }
    methods
}

// The type of "new pkg.Foo()" starts at pkg. A deprecation warning is
// attached to Foo, whereas the utility inspection highlights the full type.
fn constructed_type(root: Node<'_>, at: u32) -> Option<usize> {
    let pos = at as usize;
    let mut node = root.descendant_for_byte_range(pos, pos + 1)?;
    for _ in 0..64 {
        if node.kind() == "object_creation_expression" {
            if node
                .named_children(&mut node.walk())
                .any(|n| n.kind() == "class_body")
            {
                return None;
            }
            let ty = node.child_by_field_name("type")?;
            return ty.byte_range().contains(&pos).then_some(ty.start_byte());
        }
        node = node.parent()?;
    }
    None
}

impl Collector<'_> {
    pub(super) fn library_usage(
        &mut self,
        r: &mut Resolver<'_>,
        file: u32,
        text: &str,
        root: Node<'_>,
        project_files: usize,
    ) -> Result<()> {
        let db = r.db;
        let enabled = |id| {
            self.profile
                .level(id, Severity::Warning)
                .is_some_and(|s| s >= self.minimum)
        };
        let (deprecations, utilities) = (enabled(DEPRECATED), enabled(UTILITY));
        if project_files == db.files.len() || !(deprecations || utilities) {
            return Ok(());
        }
        let mut names = HashSet::new();
        let mut classes = HashSet::new();
        for source in &db.files[project_files..] {
            self.budget.check()?;
            let unit = &source.unit;
            if deprecations {
                names.extend(
                    unit.symbols
                        .iter()
                        .filter(|s| deprecated(s))
                        .map(|s| s.name.as_str()),
                );
            }
            if utilities && utility(unit) {
                classes.insert(unit.symbols[0].name.as_str());
            }
        }
        if names.is_empty() && classes.is_empty() {
            return Ok(());
        }
        for (n, site) in db.unit(file).refs.iter().enumerate() {
            if n % 256 == 0 {
                self.budget.check()?
            }
            let check_new = site.kind == UseKind::New && classes.contains(site.name.as_str());
            if !check_new && !names.contains(site.name.as_str()) {
                continue;
            }
            let Some(target) = r.definition(RefId {
                file,
                local: n as u32,
            }) else {
                continue;
            };
            let mut id = target.symbol;
            if target.parameter.is_some() || (id.file as usize) < project_files {
                continue;
            }
            let symbol = db.symbol(id);
            if check_new
                && utility(db.unit(id.file))
                && let Some(start) = constructed_type(root, site.at.start)
                && !suppression::java(root, text, start, UTILITY)
            {
                let name = db.fqn(SymbolId {
                    file: id.file,
                    local: 0,
                });
                self.add(
                    self.lines.position(start)?,
                    Severity::Warning,
                    Some(UTILITY),
                    format!("Instantiation of utility class '{name}'"),
                );
            }
            if symbol.kind == Kind::Constructor
                && !deprecated(symbol)
                && let Some(owner) = db.owner_type(id)
            {
                id = owner;
            }
            if deprecations
                && deprecated(db.symbol(id))
                && !suppression::java(root, text, site.at.start as usize, DEPRECATED)
            {
                self.add(
                    crate::source::position(site.at),
                    Severity::Warning,
                    Some(DEPRECATED),
                    description(r, id),
                );
            }
        }
        Ok(())
    }
}
