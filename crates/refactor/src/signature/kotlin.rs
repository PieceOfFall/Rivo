//! Kotlin has callable references and trailing lambdas outside value_arguments.
//! Neither can be safely handled by a permutation of positional arguments.
use super::Analysis;
use crate::Stop;
use anyhow::Result;
use rivo_core::Project;
use rivo_syntax::{Lang, UseKind, syntax_tree};

impl Analysis<'_> {
    pub fn check_kotlin(&mut self, project: &Project, name: &str) -> Result<()> {
        let db = self.resolver.db;
        for source in &db.files {
            if source.unit.lang != Lang::Kotlin {
                continue;
            }
            self.budget.check()?;
            for import in &source.unit.imports {
                if import.alias.is_some() && self.family.iter().any(|&id| import.path == db.fqn(id))
                {
                    return Err(Stop::new(
                        "unsupported_caller",
                        "Expand the Kotlin import alias before changing this signature.",
                    )
                    .at(&source.path, import.at)
                    .into());
                }
            }
            let mut tree = None;
            for r in &source.unit.refs {
                if r.name != name || !matches!(r.kind, UseKind::Call | UseKind::Value) {
                    continue;
                }
                self.budget.check()?;
                if tree.is_none() {
                    tree = Some(syntax_tree(
                        Lang::Kotlin,
                        &source.checked_text(project)?,
                        self.budget,
                    )?);
                }
                let Some(id) = tree.as_ref().and_then(|t| {
                    t.root_node()
                        .descendant_for_byte_range(r.at.start as usize, r.at.end as usize)
                }) else {
                    continue;
                };
                let Some(parent) = id.parent() else { continue };
                if parent.kind() == "callable_reference"
                    || parent.kind() == "navigation_expression"
                        && parent
                            .children(&mut parent.walk())
                            .any(|n| n.kind() == "::")
                {
                    return Err(Stop::new(
                        "method_reference",
                        "Expand the Kotlin callable reference before changing this signature.",
                    )
                    .at(&source.path, r.at)
                    .into());
                }
                if r.kind != UseKind::Call {
                    continue;
                }
                let call = if parent.kind() == "navigation_expression" {
                    parent.parent()
                } else {
                    Some(parent)
                };
                if call
                    .into_iter()
                    .flat_map(|c| [Some(c), c.parent()])
                    .flatten()
                    .any(|n| {
                        n.kind() == "call_expression"
                            && n.named_children(&mut n.walk())
                                .any(|s| s.kind() == "annotated_lambda")
                    })
                {
                    return Err(Stop::new(
                        "unsupported_caller",
                        "Move the trailing lambda into the argument list first.",
                    )
                    .at(&source.path, r.at)
                    .into());
                }
            }
        }
        Ok(())
    }
}
