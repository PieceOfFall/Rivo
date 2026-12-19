//! Java 8 type annotations on method returns and parameters. Dimensions
//! after the declarator precede those on the element type (JLS 10.2).
use super::{Extractor, Node, annotation, field};
use crate::{Span, TypeAnnotations};

pub(super) fn record(x: &mut Extractor<'_>, node: Node<'_>, at: Span, prefix: bool) {
    let Some(mut ty) = field(node, "type") else {
        return;
    };
    let trailing = field(node, "dimensions");
    if trailing.is_none()
        && !matches!(
            ty.kind(),
            "array_type" | "scoped_type_identifier" | "generic_type" | "annotated_type"
        )
    {
        return;
    }
    let mut result = TypeAnnotations::default();
    if let Some(dims) = trailing {
        dimensions(x, dims, &mut result);
        result.postfix = result.dimensions;
    }
    if ty.kind() == "array_type" {
        if let Some(dims) = field(ty, "dimensions") {
            dimensions(x, dims, &mut result);
        }
        if let Some(element) = field(ty, "element") {
            ty = element;
        }
    }
    // Type arguments, bounds and enclosing types have independent paths.
    if ty.kind() == "generic_type"
        && let Some(base) = ty.named_child(0)
    {
        ty = base;
    }
    if matches!(ty.kind(), "scoped_type_identifier" | "annotated_type") {
        for n in ty.named_children(&mut ty.walk()) {
            if let Some(attr) = annotation(x, n) {
                result.explicit.push((result.dimensions, attr));
            }
        }
    }
    if !result.explicit.is_empty() || (prefix && result.dimensions > 0) {
        x.unit.type_attrs.insert(at.start, result);
    }
}

fn dimensions(x: &Extractor<'_>, node: Node<'_>, result: &mut TypeAnnotations) {
    for n in node.children(&mut node.walk()) {
        if n.kind() == "[" {
            result.dimensions = result.dimensions.saturating_add(1);
        } else if let Some(attr) = annotation(x, n) {
            result.explicit.push((result.dimensions, attr));
        }
    }
}

/// Keep annotation paths and declaration offsets in their own structures.
/// A Java type used for resolution or presentation has no annotation
/// argument expressions, even when a value contains commas or brackets.
pub(crate) fn spelling(x: &Extractor<'_>, node: Node<'_>) -> String {
    let source = x.text(node);
    if !source.contains(['@', '/']) {
        return source.to_owned();
    }
    let mut text = String::with_capacity(source.len());
    let mut cursor = node.walk();
    loop {
        let token = cursor.node();
        if !matches!(
            token.kind(),
            "annotation" | "marker_annotation" | "block_comment" | "line_comment"
        ) {
            if cursor.goto_first_child() {
                continue;
            }
            let part = x.text(token);
            if matches!(part, "extends" | "super") {
                text.push(' ');
                text.push_str(part);
                text.push(' ');
            } else {
                text.push_str(part);
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return text;
            }
        }
    }
}
