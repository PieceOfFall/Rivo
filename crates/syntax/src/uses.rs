//! Expression edges refer to identifier offsets in the same file.
//! AST handles and source text never enter the persistent cache.
use crate::{
    Expr, Lang, Reference, UseKind,
    parse::{Extractor, child, field},
};
use tree_sitter::Node;

pub(crate) fn reference_member(node: Node<'_>) -> Option<Node<'_>> {
    node.children(&mut node.walk())
        .filter(|n| !n.is_extra())
        .last()
}

fn method_arguments(x: &mut Extractor<'_>, name: Node<'_>, args: Option<Node<'_>>) {
    let Some(args) = args else { return };
    let spellings = args
        .named_children(&mut args.walk())
        .filter(|arg| !arg.is_extra())
        .map(|arg| crate::java::type_annotations::spelling(x, arg))
        .collect();
    x.unit
        .method_arguments
        .push((name.start_byte() as u32, spellings));
}

fn access_receiver(x: &Extractor<'_>, access: Node<'_>, target: Node<'_>, name: Node<'_>) -> Expr {
    // In a qualified super access, the grammar's object field covers
    // only the qualifier. The super keyword is its named sibling.
    if x.unit.lang == Lang::Java
        && name.start_byte().saturating_sub(target.end_byte()) >= ".super.".len()
        && target.kind() != "super"
        && child(access, "super").is_some()
    {
        return Expr::QualifiedSuper(x.text(target).into());
    }
    expr(x, Some(target))
}

pub fn record<'t>(
    x: &mut Extractor<'_>,
    n: Node<'t>,
    p: Node<'t>,
    owner: Option<u32>,
    ancestors: impl Iterator<Item = Node<'t>>,
) {
    let mut receiver = Expr::Unqualified;
    let mut args = vec![];
    let kind = match n.kind() {
        "type_identifier" if p.kind() == "type_parameter" => return,
        "type_identifier" => {
            let mut base = p;
            let mut terminal = true;
            if p.kind() == "scoped_type_identifier" {
                let (target, outer) = qualifier(x, n, p);
                receiver = target;
                terminal = outer.end_byte() == n.end_byte();
                if !terminal && x.text(n).starts_with(char::is_lowercase) {
                    return;
                }
                if let Some(next) = outer.parent() {
                    base = next;
                }
            }
            if base.kind() == "generic_type"
                && let Some(next) = base.parent()
            {
                base = next
            }
            if terminal && base.kind() == "object_creation_expression" {
                args = arguments(x, field(base, "arguments"));
                UseKind::New
            } else {
                UseKind::Type
            }
        }
        "identifier" => match p.kind() {
            "lambda_expression" if field(p, "parameters") == Some(n) => return,
            "method_invocation" if field(p, "name") == Some(n) => {
                method_arguments(x, n, field(p, "type_arguments"));
                let context = crate::ResultContext::call(x, p, ancestors);
                if context != crate::ResultContext::Value {
                    x.unit
                        .result_contexts
                        .push((n.start_byte() as u32, context));
                }
                if let Some(target) = field(p, "object") {
                    receiver = access_receiver(x, p, target, n);
                }
                args = arguments(x, field(p, "arguments"));
                UseKind::Call
            }
            "method_reference" if p.named_child(0) != Some(n) => {
                method_arguments(x, n, child(p, "type_arguments"));
                let qualifier = p.named_children(&mut p.walk()).find(|n| !n.is_extra());
                receiver = match qualifier {
                    Some(q)
                        if q.kind() == "scoped_type_identifier"
                            && reference_member(q).is_some_and(|last| x.text(last) == "super") =>
                    {
                        q.named_child(0)
                            .map_or(Expr::Unknown, |n| Expr::QualifiedSuper(x.text(n).into()))
                    }
                    Some(q)
                        if matches!(
                            q.kind(),
                            "generic_type" | "scoped_type_identifier" | "array_type"
                        ) =>
                    {
                        Expr::Typed(x.text(q).into())
                    }
                    _ => expr(x, qualifier),
                };
                UseKind::MethodRef
            }
            "field_access" if field(p, "field") == Some(n) => {
                if let Some(target) = field(p, "object") {
                    receiver = access_receiver(x, p, target, n);
                }
                UseKind::Value
            }
            "annotation"
            | "marker_annotation"
            | "user_type"
            | "provides_module_directive"
            | "uses_module_directive" => UseKind::Type,
            "element_value_pair" if field(p, "key") == Some(n) => {
                let Some(ann) = p
                    .parent()
                    .filter(|list| list.kind() == "annotation_argument_list")
                    .and_then(|list| list.parent())
                    .filter(|ann| ann.kind() == "annotation")
                    .and_then(|ann| field(ann, "name"))
                else {
                    return;
                };
                receiver = Expr::Typed(x.text(ann).into());
                UseKind::Call
            }
            "scoped_identifier" => {
                let (target, outer) = qualifier(x, n, p);
                if !outer.parent().is_some_and(|v| {
                    matches!(
                        v.kind(),
                        "marker_annotation"
                            | "annotation"
                            | "provides_module_directive"
                            | "uses_module_directive"
                    )
                }) {
                    return;
                }
                if outer.end_byte() != n.end_byte() && x.text(n).starts_with(char::is_lowercase) {
                    return;
                }
                receiver = target;
                UseKind::Type
            }
            "qualified_identifier"
            | "import"
            | "package_header"
            | "package_declaration"
            | "import_declaration"
            | "type_parameter"
            | "variable_declaration"
            | "class_parameter"
            | "parameter"
            | "inferred_parameters"
            | "break_statement"
            | "continue_statement" => return,
            "navigation_expression" if p.named_child(0) != Some(n) => {
                receiver = expr(x, p.named_child(0));
                if let Some(call) = p
                    .parent()
                    .filter(|c| c.kind() == "call_expression" && c.named_child(0) == Some(p))
                {
                    args = arguments(x, child(call, "value_arguments"));
                    UseKind::Call
                } else {
                    UseKind::Value
                }
            }
            "call_expression" if p.named_child(0) == Some(n) => {
                args = arguments(x, child(p, "value_arguments"));
                UseKind::Call
            }
            _ if field(p, "name") == Some(n) => return,
            _ => UseKind::Value,
        },
        _ => return,
    };
    let name = x.text(n).trim_matches('\u{60}');
    if name.is_empty() {
        return;
    }
    let owner_id = owner.map_or(0, |local| local + 1);
    x.unit.refs.push(Reference {
        name: name.into(),
        at: x.at(n),
        owner_id,
        kind,
        receiver,
        args: args.into_boxed_slice(),
    });
    if x.unit.lang == Lang::Java
        && kind == UseKind::Call
        && matches!(
            name,
            "getMethod"
                | "getDeclaredMethod"
                | "findVirtual"
                | "findStatic"
                | "findSpecial"
                | "forName"
                | "invokeGetterMethod"
                | "invokeSetterMethod"
        )
    {
        crate::java::reflection::record(x, p, owner_id, name);
    }
}

fn qualifier<'t>(x: &Extractor<'_>, n: Node<'t>, mut scoped: Node<'t>) -> (Expr, Node<'t>) {
    for _ in 0..64 {
        let Some(parent) = scoped
            .parent()
            .filter(|parent| parent.kind() == scoped.kind())
        else {
            break;
        };
        scoped = parent;
    }
    let target = if scoped.start_byte() == n.start_byte() {
        Expr::Unqualified
    } else if n.end_byte() - scoped.start_byte() <= 8192 {
        Expr::Typed(
            x.src[scoped.start_byte()..n.end_byte()]
                .split_whitespace()
                .collect::<String>()
                .into(),
        )
    } else {
        Expr::Unknown
    };
    (target, scoped)
}

pub(crate) fn arguments(x: &Extractor<'_>, args: Option<Node<'_>>) -> Vec<Expr> {
    let Some(args) = args else { return vec![] };
    args.named_children(&mut args.walk())
        .filter(|a| !matches!(a.kind(), "line_comment" | "block_comment"))
        .map(|n| expr(x, Some(n)))
        .collect()
}

pub(crate) fn expr(x: &Extractor<'_>, node: Option<Node<'_>>) -> Expr {
    expression(x.unit.lang, x.src, node)
}

fn array_type(n: Node<'_>, src: &str, indices: u16) -> Expr {
    let rank = n
        .children_by_field_name("dimensions", &mut n.walk())
        .map(|dim| {
            dim.children(&mut dim.walk())
                .filter(|token| token.kind() == "[")
                .count()
        })
        .sum::<usize>();
    if !(1..=255).contains(&rank) || indices as usize > rank {
        return Expr::Unknown;
    }
    field(n, "type")
        .map(|ty| {
            Expr::Typed(
                format!(
                    "{}{}",
                    &src[ty.byte_range()],
                    "[]".repeat(rank - indices as usize)
                )
                .into(),
            )
        })
        .unwrap_or_default()
}

pub fn expression(lang: Lang, source: &str, node: Option<Node<'_>>) -> Expr {
    bounded_expression(lang, source, node, 0, &mut 128)
}

fn bounded_expression(
    lang: Lang,
    source: &str,
    node: Option<Node<'_>>,
    depth: usize,
    remaining: &mut usize,
) -> Expr {
    if depth >= 24 || *remaining == 0 {
        return Expr::Unknown;
    }
    *remaining -= 1;
    let text = |n: Node<'_>| source.get(n.byte_range()).unwrap_or("");
    let Some(mut n) = node else {
        return Expr::Unknown;
    };
    if lang == Lang::Java
        && matches!(
            n.kind(),
            "character_literal"
                | "decimal_integer_literal"
                | "binary_integer_literal"
                | "octal_integer_literal"
                | "hex_integer_literal"
                | "unary_expression"
                | "binary_expression"
                | "cast_expression"
                | "parenthesized_expression"
        )
        && let Some(constant) = crate::integral::evaluate(n, source)
    {
        return Expr::Integral(constant);
    }
    for _ in 0..32 {
        if lang == Lang::Java && matches!(n.kind(), "binary_expression" | "unary_expression") {
            use crate::{Operation, Operator, Promotion};
            let Some(operator) = Operator::for_node(n) else {
                return Expr::Unknown;
            };
            let promotion = operator.promotion();
            if promotion == Promotion::Boolean {
                return Expr::Typed(arcstr::literal!("boolean"));
            }
            let mut side =
                |name: &str| bounded_expression(lang, source, field(n, name), depth + 1, remaining);
            let left = side(if promotion == Promotion::Unary {
                "operand"
            } else {
                "left"
            });
            let right = if promotion == Promotion::Unary {
                Expr::Unknown
            } else {
                side("right")
            };
            return Expr::Operation(Box::new(Operation {
                operator,
                left,
                right,
            }));
        }
        let ty = match n.kind() {
            "instanceof_expression" if lang == Lang::Java => "boolean",
            "parenthesized_expression"
            | "value_argument"
            | "unary_expression"
            | "prefix_expression" => {
                let Some(inner) = n.named_child(n.named_child_count().saturating_sub(1) as u32)
                else {
                    return Expr::Unknown;
                };
                n = inner;
                continue;
            }
            "null_literal" | "null" => return Expr::Null,
            "this" | "this_expression" => return Expr::This,
            "super" | "super_expression" => return Expr::Super,
            "identifier" | "type_identifier" => return Expr::Ref(n.start_byte() as u32),
            "array_access" => {
                let mut levels = 0;
                while n.kind() == "array_access" && levels < 32 {
                    let Some(array) = field(n, "array") else {
                        return Expr::Unknown;
                    };
                    n = array;
                    levels += 1;
                }
                let key = match n.kind() {
                    "array_creation_expression" => return array_type(n, source, levels),
                    "identifier" => Some(n),
                    "field_access" => field(n, "field"),
                    "method_invocation" => field(n, "name"),
                    _ => None,
                };
                return key
                    .map(|k| Expr::ArrayItem(k.start_byte() as u32, levels))
                    .unwrap_or_default();
            }
            "field_access" if field(n, "field").is_some_and(|f| f.kind() == "this") => {
                return field(n, "object")
                    .map(|q| Expr::EnclosingThis(text(q).into()))
                    .unwrap_or_default();
            }
            "field_access" => return ref_to(field(n, "field")),
            "method_invocation" => return ref_to(field(n, "name")),
            "navigation_expression" => {
                return ref_to(n.named_child(n.named_child_count().saturating_sub(1) as u32));
            }
            "call_expression" if lang == Lang::Kotlin => {
                let Some(callee) = n.named_child(0) else {
                    return Expr::Unknown;
                };
                n = callee;
                continue;
            }
            "object_creation_expression" if child(n, "class_body").is_some() => {
                return ref_to(crate::java::anonymous::type_token(n));
            }
            "object_creation_expression" | "cast_expression" => {
                field(n, "type").map(text).unwrap_or("")
            }
            "array_creation_expression" => return array_type(n, source, 0),
            "string_literal" | "multiline_string_literal" | "text_block" => "String",
            "character_literal" => "char",
            "true" | "false" | "boolean_literal" => "boolean",
            "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "number_literal" => {
                let s = text(n);
                if s.ends_with(['L', 'l']) {
                    "long"
                } else if s.contains('.') {
                    "double"
                } else {
                    "int"
                }
            }
            "decimal_floating_point_literal" | "hex_floating_point_literal" | "real_literal" => {
                if text(n).ends_with(['f', 'F']) {
                    "float"
                } else {
                    "double"
                }
            }
            "class_literal" => {
                if let Some(target) = n.named_child(0) {
                    let raw = text(target).trim();
                    if !raw.is_empty() {
                        let arg = match raw {
                            "boolean" => "Boolean",
                            "byte" => "Byte",
                            "short" => "Short",
                            "int" => "Integer",
                            "long" => "Long",
                            "char" => "Character",
                            "float" => "Float",
                            "double" => "Double",
                            "void" => "Void",
                            other => other,
                        };
                        return Expr::Typed(format!("java.lang.Class<{arg}>").into());
                    }
                }
                "java.lang.Class"
            }
            "lambda_expression" | "lambda_literal" => {
                return Expr::Functional(n.start_byte() as u32);
            }
            "method_reference" => {
                return reference_member(n)
                    .map(|m| Expr::Functional(m.start_byte() as u32))
                    .unwrap_or_default();
            }
            _ => return Expr::Unknown,
        };
        if ty.is_empty() {
            return Expr::Unknown;
        }
        return Expr::Typed(ty.into());
    }
    Expr::Unknown
}
fn ref_to(n: Option<Node<'_>>) -> Expr {
    n.map(|n| Expr::Ref(n.start_byte() as u32))
        .unwrap_or_default()
}
