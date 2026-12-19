//! Java member boundaries for navigation. Parsing and edit ranges keep
//! their original token extents. See docs/research/navigation/search-symbol.md.
use tree_sitter::Node;

#[derive(PartialEq, Eq)]
enum Comment {
    Ordinary,
    Javadoc,
    Markdown,
}

fn comment(src: &str, node: Node<'_>) -> Option<Comment> {
    let text = &src[node.byte_range()];
    match node.kind() {
        "line_comment" if text.starts_with("///") => Some(Comment::Markdown),
        "block_comment" if text.starts_with("/**") && text != "/**/" => Some(Comment::Javadoc),
        "block_comment" | "line_comment" => Some(Comment::Ordinary),
        _ => None,
    }
}

pub(crate) fn breaks(s: &str) -> usize {
    let mut bytes = s.bytes().peekable();
    let mut count = 0;
    while let Some(c) = bytes.next() {
        if c == b'\r' {
            bytes.next_if_eq(&b'\n');
        }
        if matches!(c, b'\r' | b'\n') {
            count += 1;
            if count > 1 {
                break;
            }
        }
    }
    count
}

pub(super) fn preceding<'t>(src: &str, node: Node<'t>) -> Node<'t> {
    let mut start = node;
    let mut markdown = None;
    let mut ordinary = true;
    let mut right = node;
    while let Some(left) = right.prev_sibling() {
        let Some(kind) = comment(src, left) else {
            break;
        };
        let gap = &src[left.end_byte()..right.start_byte()];
        match kind {
            // At Java 8 language level traditional documentation takes
            // priority over Markdown, even across a blank line.
            Comment::Javadoc => return left,
            Comment::Markdown => {
                if markdown.is_none() || (markdown == Some(right) && breaks(gap) == 1) {
                    markdown = Some(left);
                }
                ordinary = false;
            }
            Comment::Ordinary => {
                ordinary &= breaks(gap) <= 1;
                if ordinary
                    && left.prev_sibling().is_none_or(|prev| {
                        src[prev.end_byte()..left.start_byte()].contains(['\r', '\n'])
                    })
                {
                    start = left;
                }
            }
        }
        right = left;
    }
    markdown.unwrap_or(start)
}

fn trailing<'t>(src: &str, mut last: Node<'t>) -> Node<'t> {
    while let Some(next) = last.next_sibling()
        && comment(src, next) == Some(Comment::Ordinary)
        && !src[last.end_byte()..next.start_byte()].contains(['\r', '\n'])
    {
        last = next;
    }
    last
}

pub(crate) fn bind<'t>(src: &str, node: Node<'t>, name: Node<'t>) -> (Node<'t>, Node<'t>) {
    let (mut first, mut last) = (node, node);
    if matches!(node.kind(), "field_declaration" | "constant_declaration")
        && let Some(var) = name.parent().filter(|p| p.kind() == "variable_declarator")
    {
        // The declaration parser closes a field before each comma and
        // opens the next one at its identifier. Only the last gets ';'.
        let mut before = std::iter::successors(var.prev_sibling(), |n| n.prev_sibling());
        if before
            .find(|n| !n.is_extra())
            .is_some_and(|p| p.kind() == ",")
        {
            first = var;
        }
        let mut after = std::iter::successors(var.next_sibling(), |n| n.next_sibling());
        if after
            .find(|n| !n.is_extra())
            .is_some_and(|p| p.kind() == ",")
        {
            last = var;
        }
    }
    (preceding(src, first), trailing(src, last))
}
