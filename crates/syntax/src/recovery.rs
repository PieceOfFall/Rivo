//! Narrow workarounds for known grammar gaps. A second parse is attempted
//! only on an error, and only a clean second parse can replace the original.
//! All edits preserve byte offsets and line breaks in the source.
use crate::Lang;
use tree_sitter::{Node, Tree};

pub(crate) fn retry(lang: Lang, source: &str, tree: &Tree) -> Option<String> {
    let mut bytes = None;
    match lang {
        Lang::Java => {
            crate::java_identifiers::lexer_retry(source, &mut bytes, |at| {
                in_literal_or_comment(tree, at)
            });
            // tree-sitter-java 0.23 cannot parse a marker type annotation
            // on the ellipsis itself (String @Nullable ... names).
            for (pos, _) in source.match_indices("...") {
                let mut prefix = source[..pos].trim_end();
                while let Some((start, end)) = marker(prefix) {
                    if in_literal_or_comment(tree, start) {
                        break;
                    }
                    let buf = bytes.get_or_insert_with(|| source.as_bytes().to_vec());
                    buf[start..end].fill(b' ');
                    prefix = prefix[..start].trim_end();
                }
            }
        }
        Lang::Kotlin => {
            // The scanner occasionally loses a local class's closing brace
            // when a generic call follows an expression-bodied member.
            let mut start = 0;
            for line in source.split_inclusive('\n') {
                if let Some((_, member)) = line
                    .trim_start()
                    .strip_prefix("class ")
                    .and_then(|s| s.split_once('{'))
                    && member.contains("fun ")
                    && member.contains('=')
                    && line.trim_end().ends_with(" }")
                {
                    let position = start + line.trim_end().len() - 2;
                    if !in_literal_or_comment(tree, position) {
                        bytes.get_or_insert_with(|| source.as_bytes().to_vec())[position] = b';';
                    }
                }
                start += line.len();
            }
        }
    }
    String::from_utf8(bytes?).ok()
}

fn in_literal_or_comment(tree: &Tree, byte: usize) -> bool {
    let mut candidate = tree.root_node().descendant_for_byte_range(byte, byte + 1);
    while let Some(node) = candidate {
        if matches!(
            node.kind(),
            "line_comment"
                | "block_comment"
                | "string_literal"
                | "multiline_string_literal"
                | "character_literal"
        ) {
            return true;
        }
        candidate = node.parent();
    }
    false
}

fn marker(prefix: &str) -> Option<(usize, usize)> {
    let start = prefix
        .trim_end_matches(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'))
        .len();
    if start == prefix.len()
        || !prefix[..start].ends_with('@')
        || prefix[start..]
            .split('.')
            .any(|s| s.is_empty() || s.starts_with(|c: char| c.is_numeric()))
    {
        return None;
    }
    Some((start - 1, prefix.len()))
}

pub(crate) fn empty_collection(lang: Lang, n: Node<'_>, src: &str) -> bool {
    lang == Lang::Kotlin
        && n.is_missing()
        && n.kind() == "identifier"
        && n.parent().is_some_and(|p| {
            p.kind() == "collection_literal"
                && src[p.byte_range()]
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .is_some_and(|s| s.trim().is_empty())
        })
}
