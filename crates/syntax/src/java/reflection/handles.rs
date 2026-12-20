//! Preserve the expressions that can describe a method handle. Resolution
//! later checks the actual Java owners of the factories at these offsets.
use super::{literal, local_value, parameters};
use crate::{
    HandleSignature,
    parse::{Extractor, field},
};
use tree_sitter::Node;

fn definition<'t>(x: &Extractor<'_>, mut expr: Node<'t>) -> Option<Node<'t>> {
    for _ in 0..8 {
        expr = match expr.kind() {
            "identifier" => local_value(x, expr)?,
            "parenthesized_expression" => expr.named_child(0)?,
            _ => return Some(expr),
        };
    }
    None
}

pub(super) fn signature(x: &Extractor<'_>, mut expr: Node<'_>) -> Option<HandleSignature> {
    let mut result = None;
    let mut factories = Vec::new();
    // methodType(returnType, anotherMethodType) takes only the parameter
    // list from the inner type. Keep the outermost return type.
    for _ in 0..6 {
        expr = definition(x, expr)?;
        if expr.kind() != "method_invocation" || expr.end_byte() - expr.start_byte() > 8192 {
            return None;
        }
        let name = field(expr, "name")?;
        factories.push(name.start_byte() as u32);
        let args = field(expr, "arguments")?;
        let mut cursor = args.walk();
        let mut values = args
            .named_children(&mut cursor)
            .filter(|v| !v.is_extra())
            .take(257)
            .collect::<Vec<_>>()
            .into_iter();
        match x.text(name) {
            "methodType" => {
                let ty = literal(x, definition(x, values.next()?)?)?;
                result.get_or_insert(ty);
                if let [value] = values.as_slice()
                    && let Some(nested) = definition(x, *value)
                    && nested.kind() == "method_invocation"
                {
                    expr = nested;
                    continue;
                }
            }
            "of" | "asList" if result.is_some() => {}
            _ => return None,
        }
        return Some(HandleSignature {
            factories: factories.into_boxed_slice(),
            result: result?,
            parameters: parameters(x, values)?,
        });
    }
    None
}
