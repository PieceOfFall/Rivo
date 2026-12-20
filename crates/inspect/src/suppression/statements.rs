//! SuppressionUtil uses the previous non-whitespace PSI sibling of the
//! nearest statement. The enclosing statement is not a fallback.
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{JavaText, Unit};
use std::collections::HashMap;
use tree_sitter::{Node, Tree};

pub(super) struct Statements {
    tree: Tree,
    comments: HashMap<usize, String>,
}

pub(super) fn collect(
    tree: &Tree,
    unit: &Unit,
    text: &str,
    budget: &Budget,
) -> Result<Option<Statements>> {
    if !text.contains("noinspection") {
        return Ok(None);
    }
    let mut comments = HashMap::new();
    for (index, (range, kind)) in unit.java_text().iter().enumerate() {
        if index.is_multiple_of(128) {
            budget.check()?;
        }
        if *kind != JavaText::Comment {
            continue;
        }
        let start = range.start as usize;
        if let Some(list) = line_ids(&text[start..range.end as usize]) {
            comments.insert(start, list.to_owned());
        }
    }
    Ok((!comments.is_empty()).then(|| Statements {
        tree: tree.clone(),
        comments,
    }))
}

fn whitespace(c: char) -> bool {
    c.is_ascii_whitespace() || c == '\x0b'
}

/// SUPPRESS_IN_LINE_COMMENT_PATTERN captures a comma-separated list of
/// LocalInspectionTool.VALID_ID_PATTERN tokens before any trailing prose.
fn line_ids(comment: &str) -> Option<&str> {
    let tail = comment
        .strip_prefix("//")?
        .trim_start_matches(whitespace)
        .strip_prefix("noinspection")?;
    if !tail.starts_with(whitespace) {
        return None;
    }
    let list = tail.trim_start_matches(whitespace);
    let mut rest = list;
    let mut end = 0;
    loop {
        let next = rest.trim_start_matches(|c: char| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')
        });
        if rest.len() == next.len() {
            break;
        }
        end = list.len() - next.len();
        let Some(tail) = next.trim_start_matches(whitespace).strip_prefix(',') else {
            break;
        };
        rest = tail.trim_start_matches(whitespace);
    }
    (end > 0).then_some(&list[..end])
}

fn statement(node: Node<'_>) -> bool {
    let kind = node.kind();
    if kind == "switch_expression" {
        return rivo_syntax::switch_statement(node);
    }
    if kind.ends_with("_statement") || kind == "explicit_constructor_invocation" {
        return true;
    }
    let parent = node.parent().map(|p| p.kind());
    if matches!(
        parent,
        Some("block" | "constructor_body" | "switch_block_statement_group")
    ) {
        // Local declarations (including a local class) have a declaration
        // statement in PSI. A block can also be a statement on its own.
        return (node.is_named() || kind == ";") && !node.is_extra();
    }
    matches!(kind, "block" | ";")
        && matches!(
            parent,
            Some(
                "if_statement"
                    | "while_statement"
                    | "do_statement"
                    | "labeled_statement"
                    | "for_statement"
                    | "enhanced_for_statement"
            )
        )
}

impl Statements {
    pub(super) fn covers(&self, byte: usize, id: &str) -> bool {
        let mut current = self
            .tree
            .root_node()
            .descendant_for_byte_range(byte, byte + 1);
        while let Some(node) = current {
            if statement(node) {
                return node
                    .prev_sibling()
                    .filter(|n| n.kind() == "line_comment")
                    .and_then(|n| self.comments.get(&n.start_byte()))
                    .is_some_and(|list| super::java_ids(list, id));
            }
            current = node.parent();
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::line_ids;

    #[test]
    fn suppression_comment_captures_only_the_id_list() {
        assert_eq!(
            line_ids("// noinspection a.b,  C-D  reason"),
            Some("a.b,  C-D")
        );
        assert_eq!(line_ids("//noinspection abc def,ghi"), Some("abc"));
        assert_eq!(line_ids("//noinspection\tunused,"), Some("unused"));
        assert_eq!(line_ids("//noinspectionFoo"), None);
        assert_eq!(line_ids("///noinspection unused"), None);
        assert_eq!(line_ids("// other noinspection unused"), None);
    }
}
