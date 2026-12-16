//! Validate an exact range of sibling statements. No line-based expansion.
use super::{Request, Selection};
use crate::{Stop, target};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{Resolver, Snapshot, SymbolId};
use rivo_syntax::{Kind, Lang, UseKind};
use tree_sitter::Node;

fn invalid() -> Stop {
    Stop::new(
        "invalid_selection",
        "Select complete consecutive statements in one Java block.",
    )
}

impl<'a, 't> Selection<'a, 't> {
    pub(super) fn new(
        db: &'a Snapshot,
        file: u32,
        req: &'a Request,
        source: &'a str,
        root: Node<'t>,
        budget: &'a Budget,
    ) -> Result<Self> {
        let name = req.new_name.as_str();
        if !target::valid(name, Lang::Java) || name == "yield" {
            return Err(Stop::new(
                "invalid_name",
                "Choose a valid unqualified Java method name.",
            )
            .into());
        }
        let range = req.range(source, invalid)?;
        let mut block = root
            .named_descendant_for_byte_range(range.start, range.end)
            .ok_or_else(invalid)?;
        while block.kind() != "block" || block.start_byte() == range.start {
            block = block.parent().ok_or_else(invalid)?;
        }
        let mut first = None;
        let mut end = None;
        let mut last = None;
        for (index, child) in block.children(&mut block.walk()).enumerate() {
            if index % 256 == 0 {
                budget.check()?;
            }
            if child.end_byte() <= range.start || child.start_byte() >= range.end {
                continue;
            }
            if matches!(child.kind(), "{" | "}") {
                return Err(invalid().into());
            }
            first.get_or_insert(child.start_byte());
            end = Some(child.end_byte());
            if !child.is_extra() && child.kind() != ";" {
                last = Some(child.kind());
            }
        }
        if first != Some(range.start) || end != Some(range.end) || last.is_none() {
            return Err(invalid().into());
        }
        let terminal = last == Some("return_statement");
        let mut node = block;
        while node.kind() != "method_declaration" {
            match node.kind() {
                "class_body" | "lambda_expression" | "constructor_body" | "static_initializer" => {
                    return Err(scope().into());
                }
                "try_statement"
                | "try_with_resources_statement"
                | "catch_clause"
                | "finally_clause" => {
                    return Err(Stop::new(
                        "control_flow",
                        "Select the whole try statement to preserve exception handling and assignments.",
                    ).into());
                }
                _ => {}
            }
            node = node.parent().ok_or_else(invalid)?;
        }
        if node
            .parent()
            .and_then(|n| n.parent())
            .is_none_or(|n| n.kind() != "class_declaration")
        {
            return Err(scope().into());
        }
        let mut ancestor = node;
        while let Some(parent) = ancestor.parent() {
            if matches!(
                parent.kind(),
                "method_declaration"
                    | "constructor_declaration"
                    | "object_creation_expression"
                    | "block"
            ) {
                return Err(scope().into());
            }
            ancestor = parent;
        }
        let at = node
            .child_by_field_name("name")
            .ok_or_else(invalid)?
            .start_byte();
        let local = db
            .unit(file)
            .symbols
            .iter()
            .position(|s| s.kind == Kind::Method && s.at.start as usize == at)
            .ok_or_else(invalid)? as u32;
        let selected = Self {
            db,
            method: SymbolId { file, local },
            source,
            budget,
            node,
            name,
            range,
            terminal,
        };
        selected.check_name()?;
        selected.check_control()?;
        Ok(selected)
    }

    fn check_name(&self) -> Result<()> {
        let db = self.db;
        let owner = db.owner_type(self.method).ok_or_else(scope)?;
        let conflict = || {
            Stop::new(
                "name_conflict",
                format!(
                    "Choose a fresh method name. '{}' is already in use.",
                    self.name
                ),
            )
        };
        if matches!(
            self.name,
            "getClass"
                | "equals"
                | "wait"
                | "notify"
                | "notifyAll"
                | "hashCode"
                | "toString"
                | "clone"
                | "finalize"
        ) {
            return Err(conflict().into());
        }
        let lineage = Resolver::new(db).assignable_types(&db.fqn(owner));
        for &id in db.named(self.name) {
            self.budget.check()?;
            if db.symbol(id).kind == Kind::Method
                && db
                    .owner_type(id)
                    .is_some_and(|t| lineage.contains(&db.fqn(t)))
            {
                return Err(conflict().at(db.path(id.file), db.symbol(id).at).into());
            }
        }
        for &id in db.references_named(self.name) {
            self.budget.check()?;
            if id.file != owner.file {
                continue;
            }
            let r = db.reference(id);
            if db.symbol(owner).extent.contains(&r.at.start)
                && matches!(r.kind, UseKind::Call | UseKind::MethodRef)
            {
                return Err(conflict().at(db.path(id.file), r.at).into());
            }
        }
        Ok(())
    }

    fn check_control(&self) -> Result<()> {
        let mut cursor = self.node.walk();
        let mut count = 0usize;
        loop {
            if count.is_multiple_of(256) {
                self.budget.check()?;
            }
            count += 1;
            let node = cursor.node();
            let kind = node.kind();
            if matches!(
                kind,
                "class_declaration"
                    | "interface_declaration"
                    | "record_declaration"
                    | "enum_declaration"
                    | "class_body"
                    | "type_pattern"
                    | "record_pattern"
            ) || (kind == "instanceof_expression" && node.child_by_field_name("name").is_some())
            {
                return Err(scope().into());
            }
            if self.range.contains(&node.start_byte()) {
                match kind {
                    "lambda_expression" => return Err(scope().into()),
                    "return_statement" if !self.terminal => return Err(jump().into()),
                    "break_statement" | "continue_statement" if !self.internal_jump(node) => {
                        return Err(jump().into());
                    }
                    "yield_statement" => return Err(jump().into()),
                    "string_literal" if self.source[node.byte_range()].starts_with("\"\"\"") => {
                        return Err(Stop::new(
                            "unsupported_scope",
                            "Text block indentation must stay unchanged.",
                        )
                        .into());
                    }
                    _ => {}
                }
            }
            if cursor.goto_first_child() {
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return Ok(());
                }
            }
        }
    }

    fn internal_jump(&self, node: Node<'t>) -> bool {
        if node
            .named_children(&mut node.walk())
            .any(|c| c.kind() == "identifier")
        {
            return false;
        }
        let mut parent = node.parent();
        while let Some(p) = parent {
            if !self.range.contains(&p.start_byte()) {
                break;
            }
            if matches!(
                p.kind(),
                "for_statement" | "enhanced_for_statement" | "while_statement" | "do_statement"
            ) || (p.kind() == "switch_expression" && node.kind() == "break_statement")
            {
                return true;
            }
            parent = p.parent();
        }
        false
    }
}

fn jump() -> Stop {
    Stop::new(
        "control_flow",
        "A return, break or continue would cross the new method boundary.",
    )
}

fn scope() -> Stop {
    Stop::new(
        "unsupported_scope",
        "Choose a Java class method without nested class, pattern or lambda scope in the selection.",
    )
}
