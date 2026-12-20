pub(crate) mod anonymous;
pub(crate) mod duplicates;
mod effects;
mod functional;
pub(crate) mod patterns;
pub(crate) mod ranges;
pub(crate) mod reflection;
pub(crate) mod type_annotations;
pub(crate) mod visits;
use crate::{
    Annotation, Import, JavaText, Kind, Parameter, Symbol,
    parse::{Extractor, child, field},
};
use tree_sitter::Node;

pub(crate) fn visit<'t>(
    x: &mut Extractor<'_>,
    node: Node<'t>,
    owner: Option<u32>,
    patterns: &mut patterns::Flow<'t>,
    ancestors: impl Iterator<Item = Node<'t>>,
) -> Option<u32> {
    match node.kind() {
        "line_comment" | "block_comment" | "string_literal" | "character_literal" => {
            if x.references && node.kind() == "block_comment" {
                crate::javadoc::collect(x, node, owner);
            }
            let kind = match node.kind() {
                "string_literal" if x.text(node).starts_with("\"\"\"") => JavaText::TextBlock,
                "string_literal" => JavaText::String,
                "character_literal" => JavaText::Character,
                _ => JavaText::Comment,
            };
            x.unit
                .java_text
                .push((node.start_byte() as u32..node.end_byte() as u32, kind));
        }
        "class_body" => return anonymous::declare(x, node, owner).or(owner),
        "instanceof_expression" | "break_statement" | "continue_statement" => {
            patterns.visit(x, node, owner, ancestors);
        }
        "lambda_expression" => functional::visit(x, node, owner),
        "module_declaration" => {
            x.unit.container_annotations = node
                .named_children(&mut node.walk())
                .filter_map(|n| annotation(x, n))
                .collect();
            x.unit.module = Some(Box::new(crate::JavaModule {
                name: field(node, "name").map_or_else(String::new, |n| qualified_name(x, n)),
                ..Default::default()
            }));
        }
        "exports_module_directive" => {
            if let Some(name) = field(node, "package") {
                let package = qualified_name(x, name);
                if let Some(module) = &mut x.unit.module {
                    module.exports.insert(package);
                }
            }
        }
        "uses_module_directive" | "provides_module_directive" => {
            // 'provides X with Y, Z' makes Y and Z entry points. X is
            // still a type reference but is not a provider.
            let provided = field(node, "provided");
            for name in node.named_children(&mut node.walk()).filter(|n| {
                matches!(n.kind(), "identifier" | "scoped_identifier") && Some(*n) != provided
            }) {
                let service = qualified_name(x, name);
                if let Some(module) = &mut x.unit.module {
                    module.services.push(service);
                }
            }
        }
        "method_reference" if x.references => functional::reference(x, node),
        "package_declaration" => {
            x.unit.container_annotations = node
                .named_children(&mut node.walk())
                .filter_map(|n| annotation(x, n))
                .collect();
            if let Some(name) = node
                .named_children(&mut node.walk())
                .find(|n| matches!(n.kind(), "identifier" | "scoped_identifier"))
            {
                x.unit.package = x.text(name).to_string();
            }
        }
        "import_declaration" => {
            if let Some(name) = node
                .named_children(&mut node.walk())
                .find(|n| matches!(n.kind(), "identifier" | "scoped_identifier"))
            {
                let mut path = x.text(name).to_string();
                if child(node, "asterisk").is_some() {
                    path.push_str(".*");
                }
                let is_static = node
                    .children(&mut node.walk())
                    .any(|n| n.kind() == "static");
                x.unit.imports.push(Import {
                    path,
                    is_static,
                    alias: None,
                    at: x.at(name),
                });
            }
        }
        "field_declaration" | "constant_declaration" | "local_variable_declaration" => {
            let kind = match node.kind() {
                "local_variable_declaration" => Kind::Local,
                "constant_declaration" => Kind::Constant,
                _ => Kind::Field,
            };
            let ty = field(node, "type").map(|n| x.text(n)).unwrap_or("");
            for var in node
                .named_children(&mut node.walk())
                .filter(|n| n.kind() == "variable_declarator")
            {
                let Some(name) = field(var, "name") else {
                    continue;
                };
                let mut sym = x.symbol(kind, node, name, owner);
                sym.ty = ty.to_string();
                let initializer = field(var, "value");
                sym.value = crate::uses::expr(x, initializer);
                if let Some(d) = field(var, "dimensions") {
                    sym.ty.push_str(x.text(d));
                }
                if kind == Kind::Local {
                    sym.extent.end = scope_end(node);
                }
                enrich(x, node, &mut sym);
                let literal = matches!(
                    sym.value,
                    crate::Expr::Integral(crate::Integral::Int(i)) if i < 0
                ) && (kind == Kind::Constant || sym.has_flag("final"))
                    && initializer.is_some_and(is_hex_literal);
                let id = x.add(sym);
                if literal {
                    x.unit.negative_hex_initializers.push(id);
                }
            }
        }
        "catch_formal_parameter" | "enhanced_for_statement" | "resource" => {
            if let Some(name) = field(node, "name") {
                let mut sym = x.symbol(Kind::Local, node, name, owner);
                sym.ty = field(node, "type")
                    .or_else(|| child(node, "catch_type"))
                    .map(|n| x.text(n))
                    .unwrap_or("")
                    .into();
                if let Some(dims) = field(node, "dimensions") {
                    sym.ty.push_str(x.text(dims));
                }
                if node.kind() != "enhanced_for_statement" {
                    sym.extent.end = scope_end(node);
                }
                x.add(sym);
            }
        }
        _ => {
            let kind = match node.kind() {
                "class_declaration" => Kind::Class,
                "record_declaration" => Kind::Record,
                "interface_declaration" => Kind::Interface,
                "enum_declaration" => Kind::Enum,
                "annotation_type_declaration" => Kind::Annotation,
                "method_declaration" | "annotation_type_element_declaration" => Kind::Method,
                "constructor_declaration" | "compact_constructor_declaration" => Kind::Constructor,
                "enum_constant" => Kind::Constant,
                _ => return owner,
            };
            let Some(name) = field(node, "name") else {
                return owner;
            };
            let mut symbol = x.symbol(kind, node, name, owner);
            if let Some(ty) = field(node, "type") {
                symbol.ty = type_annotations::spelling(x, ty);
                if let Some(d) = field(node, "dimensions") {
                    symbol.ty.push_str(&type_annotations::spelling(x, d));
                }
            }
            if let Some(params) = field(node, "parameters") {
                for p in params.named_children(&mut params.walk()) {
                    if let Some(param) = parameter(x, p) {
                        if let Some(modifiers) = child(p, "modifiers") {
                            let attrs: Vec<_> = modifiers
                                .named_children(&mut modifiers.walk())
                                .filter_map(|m| annotation(x, m))
                                .collect();
                            if !attrs.is_empty() {
                                x.unit.parameter_attrs.insert(param.at.start, attrs);
                            }
                        }
                        let annotated = !x.unit.parameter_annotations(&param).is_empty();
                        type_annotations::record(x, p, param.at, annotated);
                        symbol.params.push(param)
                    }
                }
            }
            if let Some(params) = field(node, "type_parameters") {
                for param in params.named_children(&mut params.walk()) {
                    let Some(name) = child(param, "type_identifier") else {
                        continue;
                    };
                    let key = x.text(name).to_string();
                    if let Some(bounds) = child(param, "type_bound") {
                        for item in bounds
                            .named_children(&mut bounds.walk())
                            .filter_map(bound_type)
                        {
                            let ty = type_annotations::spelling(x, item);
                            x.unit
                                .type_bounds
                                .entry(symbol.at.start)
                                .or_default()
                                .push((key.clone(), ty));
                        }
                    }
                    symbol.type_params.push(key);
                }
            }
            if let Some(parent) = field(node, "superclass").and_then(|p| p.named_child(0)) {
                symbol.parents.push(type_annotations::spelling(x, parent));
            }
            if let Some(parents) = field(node, "interfaces")
                .or_else(|| child(node, "extends_interfaces"))
                .and_then(|p| child(p, "type_list"))
            {
                symbol.parents.extend(
                    parents
                        .named_children(&mut parents.walk())
                        .filter(|n| !n.is_extra())
                        .map(|n| type_annotations::spelling(x, n)),
                );
            }
            enrich(x, node, &mut symbol);
            if kind == Kind::Method {
                type_annotations::record(x, node, symbol.at, !symbol.annotations.is_empty());
            }
            let id = x.add(symbol);
            if x.references && kind == Kind::Class && effects::may_publish_instance(node) {
                x.unit
                    .simple_bodies
                    .push((id, crate::SimpleBody::UnverifiedInitializer));
            }
            if x.references
                && kind.callable()
                && let Some(body) = effects::classify(node)
            {
                x.unit.simple_bodies.push((id, body));
            }
            if kind == Kind::Method {
                let sym = &x.unit.symbols[id as usize];
                let owner_final = sym
                    .owner
                    .is_some_and(|o| x.unit.symbols[o as usize].has_flag("final"));
                let non_overridable = sym.has_flag("private")
                    || sym.has_flag("static")
                    || sym.has_flag("final")
                    || owner_final;
                let ref_return = !sym.ty.is_empty()
                    && !matches!(
                        sym.ty.as_str(),
                        "void"
                            | "boolean"
                            | "byte"
                            | "short"
                            | "char"
                            | "int"
                            | "long"
                            | "float"
                            | "double"
                    );
                if non_overridable && ref_return && effects::inferred_nullable_return(node, x.src) {
                    x.unit.inferred_nullable.push(id);
                }
            }
            if kind.is_type()
                && node.parent().is_some_and(|parent| {
                    matches!(
                        parent.kind(),
                        "block"
                            | "constructor_body"
                            | "switch_block_statement_group"
                            | "switch_block"
                    )
                })
            {
                x.unit.local_types.push((id, scope_end(node)));
            }
            if x.references
                && kind == Kind::Constructor
                && let Some(call) = field(node, "body")
                    .and_then(|body| child(body, "explicit_constructor_invocation"))
                && let Some(token) = field(call, "constructor")
            {
                let arguments =
                    crate::uses::arguments(x, field(call, "arguments")).into_boxed_slice();
                x.unit.delegates.push((
                    id,
                    crate::ConstructorCall::Source {
                        current: token.kind() == "this",
                        arguments,
                    },
                ));
            }
            if kind.callable()
                && let Some(list) = child(node, "throws")
            {
                let types = list
                    .named_children(&mut list.walk())
                    .filter_map(bound_type)
                    .map(|n| x.text(n).to_owned())
                    .collect();
                x.unit.record_exceptions(id, types);
            }
            return Some(id);
        }
    }
    owner
}

fn is_hex_literal(mut node: Node<'_>) -> bool {
    while node.kind() == "parenthesized_expression" {
        let Some(inner) = node
            .named_children(&mut node.walk())
            .find(|n| !n.is_extra())
        else {
            return false;
        };
        node = inner;
    }
    node.kind() == "hex_integer_literal" && !node.has_error()
}

// Comments and annotations may appear before any type in an intersection.
fn bound_type(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "annotated_type" => node.named_children(&mut node.walk()).find(|n| {
            matches!(
                n.kind(),
                "type_identifier" | "generic_type" | "scoped_type_identifier"
            )
        }),
        "type_identifier" | "generic_type" | "scoped_type_identifier" => Some(node),
        _ => None,
    }
}

fn parameter(x: &Extractor<'_>, p: Node<'_>) -> Option<Parameter> {
    let (name, mut ty) = match p.kind() {
        "formal_parameter" => (
            field(p, "name")?,
            type_annotations::spelling(x, field(p, "type")?),
        ),
        "spread_parameter" => {
            let name = child(p, "variable_declarator").and_then(|d| field(d, "name"))?;
            let ty = p.named_children(&mut p.walk()).find(|n| {
                !n.is_extra()
                    && !matches!(n.kind(), "modifiers" | "annotation" | "marker_annotation")
            })?;
            (name, format!("{}...", type_annotations::spelling(x, ty)))
        }
        _ => return None,
    };
    if let Some(d) = field(p, "dimensions") {
        ty.push_str(&type_annotations::spelling(x, d));
    }
    Some(Parameter {
        name: x.text(name).into(),
        ty,
        at: x.at(name),
    })
}
fn annotation(x: &Extractor<'_>, node: Node<'_>) -> Option<Annotation> {
    if !matches!(node.kind(), "annotation" | "marker_annotation") {
        return None;
    }
    let name = field(node, "name")?;
    let args = field(node, "arguments").map(|a| x.text(a)).unwrap_or("");
    let args = args
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(args);
    Some(Annotation {
        name: qualified_name(x, name),
        args: args.into(),
        at: x.at(node),
    })
}

fn qualified_name(x: &Extractor<'_>, node: Node<'_>) -> String {
    let text = x.text(node);
    if !text.contains('/') && !text.contains(char::is_whitespace) {
        return text.to_owned();
    }
    let mut parts = Vec::new();
    let mut current = Some(node);
    while let Some(n) = current {
        if n.kind() == "identifier" {
            parts.push(x.text(n));
            break;
        }
        if let Some(name) = field(n, "name") {
            parts.push(x.text(name));
        }
        current = field(n, "scope");
    }
    parts.reverse();
    parts.join(".")
}

fn enrich(x: &Extractor<'_>, node: Node<'_>, symbol: &mut Symbol) {
    if let Some(container) = child(node, "modifiers") {
        for m in container.children(&mut container.walk()) {
            match m.kind() {
                "annotation" | "marker_annotation" => {
                    if let Some(a) = annotation(x, m) {
                        symbol.annotations.push(a)
                    }
                }
                "line_comment" | "block_comment" => {}
                _ => symbol.flags.push(x.text(m).to_owned()),
            }
        }
    }
}

fn scope_end(node: Node<'_>) -> u32 {
    let mut p = node;
    while let Some(parent) = p.parent() {
        if matches!(
            parent.kind(),
            "block"
                | "for_statement"
                | "catch_clause"
                | "try_with_resources_statement"
                | "constructor_body"
                | "switch_block"
        ) {
            return parent.end_byte() as u32;
        }
        p = parent;
    }
    node.end_byte() as u32
}
