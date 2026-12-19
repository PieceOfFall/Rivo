//! The stable result after DetectableIndentOptionsProvider has measured
//! the file. Use relative indents of normal Java blocks. Wrapping of an
//! expression, arguments or a type list is not a new indentation level.
use super::{Doc, editorconfig_indent};
use anyhow::Result;
use tree_sitter::Node;

impl Doc<'_> {
    pub(super) fn indent(&self) -> Result<usize> {
        if let Some(size) = self.indent_size.get() {
            return Ok(*size);
        }
        let size = if let Some(size) = editorconfig_indent(self.project, self.db.path(self.id.file))
        {
            size
        } else if self.text.len() > 1_048_576 || self.text.split('\n').nth(2).is_none() {
            4
        } else {
            detect(self.declaration_tree()?.root_node(), self.text, self.budget)?.unwrap_or(4)
        };
        let _ = self.indent_size.set(size);
        Ok(size)
    }
}

fn normal(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        "program"
        | "class_body"
        | "interface_body"
        | "enum_body"
        | "annotation_type_body"
        | "enum_body_declarations"
        | "block"
        | "constructor_body"
        | "module_body"
        | "switch_block"
        | "switch_block_statement_group" => true,
        "if_statement"
        | "while_statement"
        | "do_statement"
        | "for_statement"
        | "enhanced_for_statement" => node.kind().ends_with("_statement"),
        _ => false,
    }
}

fn detect(root: Node<'_>, text: &str, budget: &rivo_core::Budget) -> Result<Option<usize>> {
    let mut cursor = root.walk();
    let mut line = None;
    let mut counted = 0;
    let mut visits = 0;
    let (mut tabs, mut spaces) = (0usize, 0usize);
    let mut sizes = [0usize; 9];
    let mut parents = vec![(0usize, 0usize)];
    loop {
        visits += 1;
        if visits % 512 == 0 {
            budget.check()?;
        }
        let node = cursor.node();
        if !matches!(node.kind(), "line_comment" | "block_comment" | "program") {
            let pos = node.start_position();
            if line != Some(pos.row) {
                line = Some(pos.row);
                let prefix = &text[node.start_byte() - pos.column..node.start_byte()];
                if prefix.bytes().all(|b| matches!(b, b' ' | b'\t')) {
                    counted += 1;
                    if prefix.contains('\t') {
                        tabs += 1;
                    } else if normal(node) {
                        while parents.len() > 1 && parents.last().unwrap().0 > pos.column {
                            parents.pop();
                        }
                        let (base, relative) = *parents.last().unwrap();
                        let delta = if pos.column == base {
                            relative
                        } else {
                            let step = pos.column - base;
                            parents.push((pos.column, step));
                            step
                        };
                        if let Some(uses) = sizes.get_mut(delta) {
                            *uses += 1;
                        }
                        spaces += usize::from(pos.column > 0);
                    }
                    if counted == 500 {
                        break;
                    }
                }
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Ok(choose(&sizes, spaces, tabs));
            }
        }
    }
    Ok(choose(&sizes, spaces, tabs))
}

// Both thresholds in IndentOptionsAdjusterImpl are strictly greater
// than 80%. A tab-dominant file uses the configured tab size (default 4).
fn choose(sizes: &[usize; 9], spaces: usize, tabs: usize) -> Option<usize> {
    if spaces <= 4 * tabs {
        return None;
    }
    (1..=8).find(|&i| 5 * sizes[i] > 4 * spaces)
}
