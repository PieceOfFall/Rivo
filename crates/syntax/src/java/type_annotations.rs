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
