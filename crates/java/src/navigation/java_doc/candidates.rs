//! JavaDocumentationProvider.getMethodCandidateInfo handles references
//! for which ordinary declaration lookup has no single result.
use super::{Doc, NBSP};
use crate::{RefId, Resolver, Snapshot, documentation::DocLibrary};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_syntax::{Lang, UseKind};
use serde_json::{Value, json};

impl Snapshot {
    pub fn unresolved_method_info(
        &self,
        project: &Project,
        file: u32,
        pos: (usize, usize),
        library: &dyn DocLibrary,
        budget: &Budget,
    ) -> Result<Option<Value>> {
        let unit = self.unit(file);
        if unit.lang != Lang::Java {
            return Ok(None);
        }
        let Some((local, r)) = unit.refs.iter().enumerate().find(|(_, r)| {
            r.kind == UseKind::Call
                && r.at.line as usize == pos.0
                && (r.at.column as usize..r.at.column as usize + r.name.encode_utf16().count())
                    .contains(&pos.1)
        }) else {
            return Ok(None);
        };
        let mut resolver = Resolver::new(self);
        let Some(candidates) = resolver.method_candidates(RefId {
            file,
            local: local as u32,
        }) else {
            return Ok(None);
        };
        let source = self.files[file as usize].checked_text(project)?;
        let tree = rivo_syntax::syntax_tree(Lang::Java, &source, budget)?;
        let Some(call) = tree
            .root_node()
            .named_descendant_for_byte_range(r.at.start as usize, r.at.end as usize)
            .and_then(|node| node.parent())
            .filter(|node| {
                node.kind() == "method_invocation"
                    && node
                        .child_by_field_name("name")
                        .is_some_and(|n| n.start_byte() == r.at.start as usize)
            })
        else {
            return Ok(None);
        };
        let expr = &source[call.byte_range()];
        ensure!(expr.len() <= 1_048_576, "Documentation exceeds 1 MiB");
        let Some(&(first, _)) = candidates.first() else {
            return Ok(Some(
                json!({"documentation":format!("No candidates found for method call **{expr}**.")}),
            ));
        };
        let doc = Doc {
            db: self,
            id: first,
            text: &source,
            tree: Default::default(),
            indent_size: Default::default(),
            resolver,
            project,
            budget,
            library,
            annotation_style: &|_| None,
            in_file_scope: &|_| false,
        };
        let mut body = format!("Candidates for method call **{expr}** are:\n");
        for (id, label) in candidates {
            budget.check()?;
            let Some(owner) = self.owner_type(id) else {
                continue;
            };
            let href = doc.method_target(id, &self.fqn(owner));
            body.push_str(&format!("\n{NBSP}{NBSP}[{label}](psi_element://{href})"));
            ensure!(body.len() <= 1_048_576, "Documentation exceeds 1 MiB");
        }
        Ok(Some(json!({"documentation":body})))
    }
}
