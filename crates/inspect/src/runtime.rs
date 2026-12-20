//! ClassOverriddenAtRuntime visits references, not imports or class names
//! extracted from text. Each resolution is checked in its own JPS scopes.
use crate::{Collector, Severity};
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_java::{RefId, Resolver, SymbolId};
use rivo_syntax::{Expr, Kind, Span, UseKind};
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

const RULE: &str = "ClassOverriddenAtRuntime";

fn class_start(root: Node<'_>, at: Span) -> usize {
    let range = at.range();
    let parent = root
        .descendant_for_byte_range(range.start, range.end)
        .and_then(|n| n.parent());
    parent
        .filter(|p| {
            p.end_byte() == range.end
                && matches!(
                    p.kind(),
                    "scoped_type_identifier" | "scoped_identifier" | "field_access"
                )
        })
        .map_or(range.start, |p| p.start_byte())
}

fn class_qualifier(r: &mut Resolver<'_>, file: u32, receiver: &Expr) -> bool {
    let Expr::Ref(start) = receiver else {
        return false;
    };
    r.db.reference_at(file, *start)
        .and_then(|site| r.definition(site))
        .is_some_and(|d| d.parameter.is_none() && r.db.symbol(d.symbol).kind.is_type())
}

impl Collector<'_> {
    pub(super) fn runtime_references(
        &mut self,
        r: &mut Resolver<'_>,
        file: u32,
        root: Node<'_>,
        project_files: usize,
        classpath: &CheckClasspath,
    ) -> Result<()> {
        let db = r.db;
        if db.files.len() <= project_files
            || !self
                .profile
                .level(RULE, Severity::Warning)
                .is_some_and(|s| s >= self.minimum)
        {
            return Ok(());
        }
        let Some(scope) = classpath.runtime_scope(self.project, self.budget)? else {
            return Ok(());
        };
        let mut names = HashSet::new();
        let mut origins = HashMap::new();
        for (index, source) in db.files.iter().enumerate().skip(project_files) {
            self.budget.check()?;
            let Some(first) = source.unit.symbols.first() else {
                continue;
            };
            if !first.kind.is_type() {
                continue;
            }
            let class = SymbolId {
                file: index as u32,
                local: 0,
            };
            let qualified = db.fqn(class);
            if let Some(entry) = scope.different_origin(&qualified) {
                names.extend(source.unit.symbols.iter().map(|s| s.name.as_str()));
                origins.insert(class.file, (qualified, entry));
            }
        }
        if origins.is_empty() {
            return Ok(());
        }
        let unit = db.unit(file);
        // PsiImportStaticStatement is distinct from PsiImportStatement.
        // Only the reference to the declaring type is relevant here.
        for import in unit.imports.iter().filter(|i| i.is_static) {
            if let Some((owner, _)) = import.path.rsplit_once('.')
                && let [id] = db.types_named(owner)
                && !db.symbol(*id).has_flag("binary_nested")
                && let Some((fqn, via)) = origins.get(&id.file)
            {
                self.runtime_class(import.at.start as usize, fqn, via)?;
            }
        }
        for (local, site) in unit.refs.iter().enumerate() {
            if local.is_multiple_of(128) {
                self.budget.check()?;
            }
            if !names.contains(site.name.as_str())
                || matches!(site.kind, UseKind::ClassLookup | UseKind::MethodLookup)
            {
                continue;
            }
            let reference = RefId {
                file,
                local: local as u32,
            };
            let Some(target) = r.definition(reference).filter(|d| d.parameter.is_none()) else {
                continue;
            };
            let Some((fqn, via)) = origins.get(&target.symbol.file) else {
                continue;
            };
            let s = db.symbol(target.symbol);
            if s.kind.is_type() || s.kind == Kind::Constructor {
                if !db.unit(target.symbol.file).symbols[0].has_flag("binary_nested") {
                    self.runtime_class(class_start(root, site.at), fqn, via)?;
                }
            } else if !matches!(site.receiver, Expr::Unqualified)
                && !class_qualifier(r, file, &site.receiver)
            {
                // Annotation attribute names are not reference expressions.
                if matches!(site.receiver, Expr::Typed(_))
                    && root
                        .descendant_for_byte_range(site.at.start as usize, site.at.end as usize)
                        .and_then(|n| n.parent())
                        .is_some_and(|p| p.kind() == "element_value_pair")
                {
                    continue;
                }
                self.add(crate::source::position(site.at),Severity::Warning,Some(RULE),
                    format!("Member '{}' of class '{fqn}' may call a different implementation at runtime because the class will be loaded from '{via}'",s.name));
            }
        }
        Ok(())
    }

    fn runtime_class(&mut self, start: usize, fqn: &str, via: &str) -> Result<()> {
        self.add(self.lines.position(start)?,Severity::Warning,Some(RULE),
            format!("Class '{fqn}' will be loaded from '{via}' at runtime, which differs from compile-time resolution"));
        Ok(())
    }
}
