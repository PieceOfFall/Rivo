use crate::{
    Annotation, Import, Kind, Parameter,
    parse::{Extractor, child, field},
};
use tree_sitter::Node;

pub fn visit(x: &mut Extractor<'_>, node: Node<'_>, owner: Option<u32>) -> Option<u32> {
    match node.kind() {
        "package_header" => {
            if let Some(p) = child(node, "qualified_identifier") {
                x.unit.package = x.text(p).into()
            }
            return owner;
        }
        "import" => {
            if let Some(p) = child(node, "qualified_identifier") {
                let mut path = x.text(p).to_owned();
                if x.text(node).trim().ends_with(".*") {
                    path.push_str(".*");
                }
                x.unit.imports.push(Import {
                    path,
                    alias: child(node, "identifier").map(|n| x.text(n).into()),
                    is_static: false,
                    at: x.at(p),
                });
            }
            return owner;
        }
        _ => {}
    }
    let kind = match node.kind() {
        "class_declaration" if token(node, "interface") => Kind::Interface,
        "class_declaration" if child(node, "enum_class_body").is_some() => Kind::Enum,
        "class_declaration" => Kind::Class,
        "object_declaration" => Kind::Object,
        "function_declaration" => Kind::Method,
        "property_declaration"
            if owner.is_some_and(|n| x.unit.symbols[n as usize].kind.callable()) =>
        {
            Kind::Local
        }
        "property_declaration" => Kind::Field,
        "class_parameter" if token(node, "val") || token(node, "var") => Kind::Field,
        "enum_entry" => Kind::Constant,
        _ => return owner,
    };
    let declaration = child(node, "variable_declaration").unwrap_or(node);
    let Some(name) = field(node, "name").or_else(|| child(declaration, "identifier")) else {
        return owner;
    };
    if name.is_missing() {
        return owner;
    }
    let mut sym = x.symbol(kind, node, name, owner);
    let params = if kind.is_type() {
        child(node, "primary_constructor").and_then(|p| child(p, "class_parameters"))
    } else {
        child(node, "function_value_parameters")
    };
    if let Some(params) = params {
        for p in params.named_children(&mut params.walk()) {
            if let Some(n) = child(p, "identifier") {
                // Kotlin function modifiers are siblings of parameter nodes.
                // Primary-constructor modifiers are children of class_parameter.
                if let Some(modifiers) = child(p, "modifiers").or_else(|| {
                    p.prev_named_sibling()
                        .filter(|n| n.kind() == "parameter_modifiers")
                }) {
                    let attrs: Vec<_> = modifiers
                        .named_children(&mut modifiers.walk())
                        .filter_map(|m| annotation(x, m))
                        .collect();
                    if !attrs.is_empty() {
                        x.unit.parameter_attrs.insert(n.start_byte() as u32, attrs);
                    }
                }
                sym.params.push(Parameter {
                    name: x.text(n).into(),
                    ty: type_text(x, p, n.end_byte()).into(),
                    at: x.at(n),
                });
            }
        }
    }
    if kind == Kind::Method || kind == Kind::Local || kind == Kind::Field {
        let offset = params.map_or(name.end_byte(), |p| p.end_byte());
        sym.ty = type_text(x, declaration, offset).into();
    }
    if let Some(modifiers) = child(node, "modifiers") {
        for m in modifiers.named_children(&mut modifiers.walk()) {
            if let Some(a) = annotation(x, m) {
                sym.annotations.push(a)
            } else {
                sym.flags.push(x.text(m).into())
            }
        }
    }
    if let Some(list) = child(node, "delegation_specifiers") {
        for p in list.named_children(&mut list.walk()) {
            let t = child(p, "constructor_invocation").unwrap_or(p);
            if let Some(ty) = child(t, "user_type") {
                sym.parents.push(x.text(ty).into());
            }
        }
    }
    if let Some(list) = child(node, "type_parameters") {
        for p in list.named_children(&mut list.walk()) {
            if let Some(ty) = child(p, "identifier") {
                sym.type_params.push(x.text(ty).into());
            }
        }
    }
    if kind == Kind::Local
        && let Some(block) = node.parent()
    {
        sym.extent.end = block.end_byte() as u32;
    }
    let id = x.add(sym);
    if kind.is_type() || kind.callable() {
        Some(id)
    } else {
        owner
    }
}

fn type_text<'a>(x: &Extractor<'a>, node: Node<'_>, after: usize) -> &'a str {
    node.named_children(&mut node.walk())
        .find(|t| {
            t.start_byte() >= after
                && matches!(
                    t.kind(),
                    "user_type" | "nullable_type" | "function_type" | "parenthesized_type"
                )
        })
        .map(|t| x.text(t))
        .unwrap_or("")
}
fn annotation(x: &Extractor<'_>, m: Node<'_>) -> Option<Annotation> {
    if m.kind() != "annotation" {
        return None;
    }
    let call = child(m, "constructor_invocation").unwrap_or(m);
    let id = child(call, "user_type")?;
    let args = child(call, "value_arguments")
        .map(|n| x.text(n))
        .unwrap_or("");
    let args = args
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(args);
    Some(Annotation {
        name: x.text(id).into(),
        args: args.into(),
        at: x.at(m),
    })
}
fn token(node: Node<'_>, kind: &str) -> bool {
    node.children(&mut node.walk()).any(|n| n.kind() == kind)
}
