//! Reflective method lookup is a reference to a method, not a call into
//! its body. Retain arguments only for statically known class literals.
mod accessors;
mod classes;
mod handles;
use crate::{
    LookupClass, LookupSite, MethodFactory, MethodLookup, Reference, UseKind,
    parse::{Extractor, child, field},
};
use tree_sitter::Node;

fn compact(x: &Extractor<'_>, n: Node<'_>) -> String {
    x.text(n).split_whitespace().collect()
}

fn literal(x: &Extractor<'_>, n: Node<'_>) -> Option<String> {
    match n.kind() {
        "class_literal" => Some(compact(x, n.named_child(0)?)),
        "field_access" if x.text(field(n, "field")?) == "TYPE" => Some(compact(x, n)),
        _ => None,
    }
}

fn array(x: &Extractor<'_>, n: Node<'_>) -> Option<Vec<String>> {
    let class = x.text(field(n, "type")?).split('<').next()?;
    if !matches!(class, "Class" | "java.lang.Class") {
        return None;
    }
    if let Some(init) = child(n, "array_initializer") {
        return init
            .named_children(&mut init.walk())
            .filter(|arg| !arg.is_extra())
            .map(|arg| literal(x, arg))
            .collect();
    }
    (compact(x, child(n, "dimensions_expr")?) == "[0]").then(Vec::new)
}

fn direct_target(x: &Extractor<'_>, node: Node<'_>) -> Option<LookupClass> {
    match node.kind() {
        "class_literal" => Some(LookupClass::Literal(literal(x, node)?)),
        "method_invocation" if x.text(field(node, "name")?) == "forName" => {
            let owner = compact(x, field(node, "object")?);
            if !matches!(owner.as_str(), "Class" | "java.lang.Class") {
                return None;
            }
            let args = field(node, "arguments")?;
            let mut cursor = args.walk();
            let mut values = args.named_children(&mut cursor).filter(|v| !v.is_extra());
            let arg = values.next()?;
            if arg.kind() != "string_literal" || values.next().is_some() {
                return None;
            }
            let binary = x.text(arg).strip_prefix('"')?.strip_suffix('"')?;
            if binary.is_empty() || binary.contains(['\\', '"']) {
                return None;
            }
            Some(LookupClass::ForName {
                owner,
                binary: binary.to_owned(),
            })
        }
        _ => None,
    }
}

/// Only accept a preceding local declaration from this block. Stop at a
/// possible assignment, a nested scope boundary or a long stretch of code.
fn local_value<'t>(x: &Extractor<'_>, target: Node<'t>) -> Option<Node<'t>> {
    let name = x.text(target);
    let mut statement = target;
    for _ in 0..24 {
        let parent = statement.parent()?;
        if parent.kind() == "block" {
            break;
        }
        if matches!(
            parent.kind(),
            "lambda_expression"
                | "class_body"
                | "for_statement"
                | "enhanced_for_statement"
                | "while_statement"
                | "do_statement"
        ) {
            return None;
        }
        statement = parent;
    }
    if statement.parent()?.kind() != "block" {
        return None;
    }
    let mut remaining = 256usize;
    for _ in 0..32 {
        if target.start_byte().saturating_sub(statement.start_byte()) > 8192
            || statement.has_error()
        {
            return None;
        }
        let mut stack = vec![statement];
        while let Some(node) = stack.pop() {
            remaining = remaining.checked_sub(1)?;
            if node.start_byte() >= target.start_byte() {
                continue;
            }
            if node.kind() == "assignment_expression" && x.text(field(node, "left")?) == name {
                return None;
            }
            if node.kind() == "variable_declarator" && x.text(field(node, "name")?) == name {
                if node.parent()? != statement || statement.kind() != "local_variable_declaration" {
                    return None;
                }
                return field(node, "value");
            }
            if node.named_child_count() > remaining {
                return None;
            }
            stack.extend(node.named_children(&mut node.walk()));
        }
        statement = statement.prev_named_sibling()?;
    }
    None
}

fn lookup(
    x: &Extractor<'_>,
    call: Node<'_>,
    owner_id: u32,
    operation: &str,
) -> Option<(Reference, MethodLookup)> {
    if call.has_error() || call.end_byte() - call.start_byte() > 8192 {
        return None;
    }
    let args = field(call, "arguments")?;
    let mut cursor = args.walk();
    let mut values = args.named_children(&mut cursor).filter(|v| !v.is_extra());
    let handle = matches!(operation, "findVirtual" | "findSpecial" | "findStatic");
    let mut target = if handle {
        values.next()?
    } else {
        field(call, "object")?
    };
    if target.kind() == "identifier" {
        target = local_value(x, target)?;
    }
    let class = direct_target(x, target)?;
    let name = values.next()?;
    if name.kind() != "string_literal" {
        return None;
    }
    let mut at = x.at(name);
    at.start += 1;
    at.column += 1;
    at.end -= 1;
    let name = x.text(name).strip_prefix('"')?.strip_suffix('"')?;
    if name.is_empty() || name.contains(['\\', '"']) {
        return None;
    }
    let reference = Reference {
        name: name.into(),
        at,
        owner_id,
        kind: UseKind::MethodLookup,
        receiver: Default::default(),
        args: Default::default(),
    };
    let factory = if handle {
        let signature = handles::signature(x, values.next()?);
        if operation == "findSpecial" {
            values.next()?;
        }
        if values.next().is_some() {
            return None;
        }
        MethodFactory::Handle {
            call: field(call, "name")?.start_byte() as u32,
            signature,
        }
    } else {
        MethodFactory::Class {
            declared: operation == "getDeclaredMethod",
            parameters: parameters(x, values),
        }
    };
    Some((reference, MethodLookup { class, factory }))
}

pub(crate) fn record(x: &mut Extractor<'_>, call: Node<'_>, owner_id: u32, operation: &str) {
    if matches!(operation, "invokeGetterMethod" | "invokeSetterMethod") {
        accessors::record(x, call, operation == "invokeSetterMethod");
    } else if operation == "forName" {
        classes::record(x, call, owner_id);
    } else if let Some((reference, lookup)) = lookup(x, call, owner_id, operation) {
        x.unit
            .lookups
            .push((x.unit.refs.len() as u32, LookupSite::Method(lookup)));
        x.unit.refs.push(reference);
    }
}

fn parameters<'t>(
    x: &Extractor<'_>,
    mut values: impl Iterator<Item = Node<'t>>,
) -> Option<Box<[String]>> {
    let mut parameters = Vec::new();
    while let Some(value) = values.next() {
        if value.kind() == "array_creation_expression" {
            if !parameters.is_empty() || values.next().is_some() {
                return None;
            }
            parameters = array(x, value)?;
            break;
        }
        parameters.push(literal(x, value)?);
    }
    (parameters.len() <= 255).then(|| parameters.into_boxed_slice())
}
