//! Mirrors IDEA's `UnnecessaryBoxingInspection` (`Integer.valueOf(x)` /
//! `new Integer(x)`) and `UnnecessaryUnboxingInspection` (`x.intValue()`).
use super::warn;
use crate::{Collector, flow::children, source::unparen};
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

pub(super) const BOXING: &str = "UnnecessaryBoxing";
pub(super) const UNBOXING: &str = "UnnecessaryUnboxing";

#[allow(clippy::too_many_arguments)]
pub(super) fn check_invocation(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
    level: Option<u16>,
    check_box: bool,
    check_unbox: bool,
) -> Result<()> {
    if level.is_some_and(|v| v < 5) {
        return Ok(());
    }
    let Some(name_node) = node.child_by_field_name("name") else {
        return Ok(());
    };
    let name = &text[name_node.byte_range()];
    let Some(args_node) = node.child_by_field_name("arguments") else {
        return Ok(());
    };
    let args: Vec<_> = children(args_node).collect();

    // `UnnecessaryBoxing`: `Wrapper.valueOf(primitiveExpr)` where boxing is unnecessary.
    if check_box
        && name == "valueOf"
        && args.len() == 1
        && let Some(obj) = node.child_by_field_name("object")
        && let Some(expected_prim) = wrapper_primitive(&text[obj.byte_range()])
        && is_primitive_expr(r, file, args[0], Some(expected_prim), text)
        && !is_boxing_necessary(r, file, node, text)
    {
        warn(
            report,
            node,
            text,
            name_node.start_byte(),
            BOXING,
            "Unnecessary boxing".to_owned(),
        )?;
    }

    // `UnnecessaryUnboxing`: `wrapperExpr.xxxValue()` where unboxing is unnecessary.
    if check_unbox
        && args.is_empty()
        && let Some((wrapper_short, _prim)) = unbox_method_info(name)
        && let Some(obj) = node.child_by_field_name("object").map(unparen)
        && receiver_is_wrapper(r, file, obj, wrapper_short)
        && !is_unboxing_necessary(r, file, node, text)
    {
        warn(
            report,
            node,
            text,
            name_node.start_byte(),
            UNBOXING,
            "Unnecessary unboxing".to_owned(),
        )?;
    }
    Ok(())
}

fn wrapper_primitive(ty: &str) -> Option<&'static str> {
    match ty.trim() {
        "Boolean" | "java.lang.Boolean" => Some("boolean"),
        "Byte" | "java.lang.Byte" => Some("byte"),
        "Short" | "java.lang.Short" => Some("short"),
        "Character" | "java.lang.Character" => Some("char"),
        "Integer" | "java.lang.Integer" => Some("int"),
        "Long" | "java.lang.Long" => Some("long"),
        "Float" | "java.lang.Float" => Some("float"),
        "Double" | "java.lang.Double" => Some("double"),
        _ => None,
    }
}

fn unbox_method_info(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "booleanValue" => Some(("Boolean", "boolean")),
        "byteValue" => Some(("Byte", "byte")),
        "shortValue" => Some(("Short", "short")),
        "charValue" => Some(("Character", "char")),
        "intValue" => Some(("Integer", "int")),
        "longValue" => Some(("Long", "long")),
        "floatValue" => Some(("Float", "float")),
        "doubleValue" => Some(("Double", "double")),
        _ => None,
    }
}

fn is_primitive_type_name(ty: &str) -> bool {
    matches!(
        ty,
        "boolean" | "byte" | "short" | "char" | "int" | "long" | "float" | "double"
    )
}

fn expr_primitive_type(
    r: &mut Resolver<'_>,
    file: u32,
    node: Node<'_>,
    text: &str,
) -> Option<String> {
    let expr = unparen(node);
    match expr.kind() {
        "true" | "false" | "instanceof_expression" => Some("boolean".to_owned()),
        "character_literal" => Some("char".to_owned()),
        "decimal_integer_literal"
        | "hex_integer_literal"
        | "octal_integer_literal"
        | "binary_integer_literal" => {
            let s = &text[expr.byte_range()];
            Some(
                if s.ends_with(['L', 'l']) {
                    "long"
                } else {
                    "int"
                }
                .to_owned(),
            )
        }
        "decimal_floating_point_literal" | "hex_floating_point_literal" => {
            let s = &text[expr.byte_range()];
            Some(
                if s.ends_with(['f', 'F']) {
                    "float"
                } else {
                    "double"
                }
                .to_owned(),
            )
        }
        "unary_expression" => {
            let op = expr
                .child_by_field_name("operator")
                .map(|o| &text[o.byte_range()]);
            if op == Some("!") {
                Some("boolean".to_owned())
            } else {
                expr.child_by_field_name("operand")
                    .and_then(|o| expr_primitive_type(r, file, o, text))
                    .map(|t| match t.as_str() {
                        "byte" | "short" | "char" => "int".to_owned(),
                        _ => t,
                    })
            }
        }
        "update_expression" => children(expr)
            .next()
            .and_then(|o| expr_primitive_type(r, file, o, text)),
        "binary_expression" => {
            let op = expr
                .child_by_field_name("operator")
                .map(|o| &text[o.byte_range()])?;
            match op {
                "&&" | "||" | "==" | "!=" | "<" | "<=" | ">" | ">=" => Some("boolean".to_owned()),
                "-" | "*" | "/" | "%" | "<<" | ">>" | ">>>" | "&" | "|" | "^" => {
                    let lt = expr
                        .child_by_field_name("left")
                        .and_then(|n| expr_primitive_type(r, file, n, text));
                    let rt = expr
                        .child_by_field_name("right")
                        .and_then(|n| expr_primitive_type(r, file, n, text));
                    match (lt.as_deref(), rt.as_deref()) {
                        (Some("boolean"), Some("boolean")) if matches!(op, "&" | "|" | "^") => {
                            Some("boolean".to_owned())
                        }
                        (Some("double"), _) | (_, Some("double")) => Some("double".to_owned()),
                        (Some("float"), _) | (_, Some("float")) => Some("float".to_owned()),
                        (Some("long"), _) | (_, Some("long")) => Some("long".to_owned()),
                        (Some(_), _) | (_, Some(_)) => Some("int".to_owned()),
                        _ => None,
                    }
                }
                "+" => {
                    let lt = expr
                        .child_by_field_name("left")
                        .and_then(|n| expr_primitive_type(r, file, n, text))?;
                    let rt = expr
                        .child_by_field_name("right")
                        .and_then(|n| expr_primitive_type(r, file, n, text))?;
                    Some(
                        match (lt.as_str(), rt.as_str()) {
                            ("double", _) | (_, "double") => "double",
                            ("float", _) | (_, "float") => "float",
                            ("long", _) | (_, "long") => "long",
                            _ => "int",
                        }
                        .to_owned(),
                    )
                }
                _ => None,
            }
        }
        "cast_expression" => expr
            .child_by_field_name("type")
            .map(|t| text[t.byte_range()].trim())
            .filter(|t| is_primitive_type_name(t))
            .map(str::to_owned),
        "ternary_expression" => {
            let ct = expr
                .child_by_field_name("consequence")
                .and_then(|n| expr_primitive_type(r, file, n, text))?;
            let at = expr
                .child_by_field_name("alternative")
                .and_then(|n| expr_primitive_type(r, file, n, text))?;
            if ct == at { Some(ct) } else { None }
        }
        "array_access" => {
            let arr = expr.child_by_field_name("array")?;
            let anchor = match arr.kind() {
                "method_invocation" => arr.child_by_field_name("name").unwrap_or(arr),
                "field_access" => arr.child_by_field_name("field").unwrap_or(arr),
                _ => arr,
            };
            let ty =
                r.db.reference_at(file, anchor.start_byte() as u32)
                    .and_then(|site| r.inferred_type(site))?;
            let elem = ty.strip_suffix("[]")?;
            is_primitive_type_name(elem).then(|| elem.to_owned())
        }
        _ => {
            let anchor = match expr.kind() {
                "method_invocation" => expr.child_by_field_name("name").unwrap_or(expr),
                "field_access" => expr.child_by_field_name("field").unwrap_or(expr),
                _ => expr,
            };
            let ty =
                r.db.reference_at(file, anchor.start_byte() as u32)
                    .and_then(|site| r.inferred_type(site))?;
            is_primitive_type_name(&ty).then_some(ty)
        }
    }
}

fn is_primitive_expr(
    r: &mut Resolver<'_>,
    file: u32,
    arg: Node<'_>,
    expected_prim: Option<&str>,
    text: &str,
) -> bool {
    let Some(ty) = expr_primitive_type(r, file, arg, text) else {
        return false;
    };
    let Some(expected) = expected_prim else {
        return true;
    };
    match expected {
        "boolean" => ty == "boolean",
        "char" => ty == "char",
        "byte" => ty == "byte",
        "short" => matches!(ty.as_str(), "byte" | "short"),
        "int" => matches!(ty.as_str(), "byte" | "short" | "char" | "int"),
        "long" => matches!(ty.as_str(), "byte" | "short" | "char" | "int" | "long"),
        "float" => matches!(
            ty.as_str(),
            "byte" | "short" | "char" | "int" | "long" | "float"
        ),
        "double" => matches!(
            ty.as_str(),
            "byte" | "short" | "char" | "int" | "long" | "float" | "double"
        ),
        _ => false,
    }
}

/// Mirrors IDEA's `UnnecessaryBoxingInspection.isBoxingNecessary`.
fn is_boxing_necessary(r: &mut Resolver<'_>, file: u32, mut expr: Node<'_>, text: &str) -> bool {
    let mut parent = match expr.parent() {
        Some(p) => p,
        None => return true,
    };
    while parent.kind() == "parenthesized_expression" {
        expr = parent;
        parent = match expr.parent() {
            Some(p) => p,
            None => return true,
        };
    }
    match parent.kind() {
        "expression_statement"
        | "synchronized_statement"
        | "method_reference"
        | "switch_expression"
        | "lambda_expression" => true,
        "method_invocation" if parent.child_by_field_name("object") == Some(expr) => true,
        "field_access" if parent.child_by_field_name("object") == Some(expr) => true,
        "variable_declarator" => parent
            .parent()
            .and_then(|d| d.child_by_field_name("type"))
            .is_none_or(|t| text[t.byte_range()].trim() == "var"),
        "cast_expression" => {
            // Casting to a type parameter (`(T) Integer.valueOf(x)`) or non-primitive wrapper
            // where primitive cannot directly convert requires boxing.
            let Some(cast_ty) = parent.child_by_field_name("type") else {
                return true;
            };
            let raw = text[cast_ty.byte_range()].trim();
            !is_primitive_type_name(raw) && wrapper_primitive(raw).is_none()
        }
        "ternary_expression" => {
            if parent.child_by_field_name("condition") == Some(expr) {
                return false;
            }
            let other = if parent.child_by_field_name("consequence") == Some(expr) {
                parent.child_by_field_name("alternative")
            } else {
                parent.child_by_field_name("consequence")
            };
            other.is_none_or(|o| !is_primitive_expr(r, file, o, None, text))
        }
        "binary_expression" => {
            let op = parent
                .child_by_field_name("operator")
                .map(|o| &text[o.byte_range()]);
            if !matches!(op, Some("==" | "!=")) {
                return false;
            }
            let other = if parent.child_by_field_name("left") == Some(expr) {
                parent.child_by_field_name("right")
            } else {
                parent.child_by_field_name("left")
            };
            other.is_none_or(|o| !is_primitive_expr(r, file, o, None, text))
        }
        "argument_list" => surrounding_call_may_be_overloaded(r, file, parent, expr, text),
        "return_statement" => enclosing_lambda_return(parent),
        _ => false,
    }
}

/// Mirrors IDEA's `UnnecessaryUnboxingInspection.isUnboxingNecessary`.
fn is_unboxing_necessary(r: &mut Resolver<'_>, file: u32, mut expr: Node<'_>, text: &str) -> bool {
    let mut parent = match expr.parent() {
        Some(p) => p,
        None => return true,
    };
    while parent.kind() == "parenthesized_expression" {
        expr = parent;
        parent = match expr.parent() {
            Some(p) => p,
            None => return true,
        };
    }
    match parent.kind() {
        "expression_statement" | "lambda_expression" => true,
        "variable_declarator" => parent
            .parent()
            .and_then(|d| d.child_by_field_name("type"))
            .is_none_or(|t| text[t.byte_range()].trim() == "var"),
        "binary_expression" => {
            let op = parent
                .child_by_field_name("operator")
                .map(|o| &text[o.byte_range()]);
            if !matches!(op, Some("==" | "!=")) {
                return false;
            }
            let other = if parent.child_by_field_name("left") == Some(expr) {
                parent.child_by_field_name("right")
            } else {
                parent.child_by_field_name("left")
            };
            other.is_none_or(|o| {
                !is_primitive_expr(r, file, o, None, text) || is_unboxing_call(r, file, o, text)
            })
        }
        "cast_expression" => {
            let Some(cast_ty) = parent.child_by_field_name("type") else {
                return true;
            };
            let raw = text[cast_ty.byte_range()].trim();
            !is_primitive_type_name(raw)
        }
        "ternary_expression" => {
            if parent.child_by_field_name("condition") == Some(expr) {
                return false;
            }
            let other = if parent.child_by_field_name("consequence") == Some(expr) {
                parent.child_by_field_name("alternative")
            } else {
                parent.child_by_field_name("consequence")
            };
            other.is_none_or(|o| !is_primitive_expr(r, file, o, None, text))
        }
        "argument_list" => surrounding_call_may_be_overloaded(r, file, parent, expr, text),
        "return_statement" => enclosing_lambda_return(parent),
        _ => false,
    }
}

fn is_unboxing_call(r: &mut Resolver<'_>, file: u32, node: Node<'_>, text: &str) -> bool {
    let expr = unparen(node);
    if expr.kind() != "method_invocation" {
        return false;
    }
    let Some(name_node) = expr.child_by_field_name("name") else {
        return false;
    };
    let Some((wrapper_short, _)) = unbox_method_info(&text[name_node.byte_range()]) else {
        return false;
    };
    let Some(args) = expr.child_by_field_name("arguments") else {
        return false;
    };
    if children(args).next().is_some() {
        return false;
    }
    expr.child_by_field_name("object")
        .map(unparen)
        .is_some_and(|obj| receiver_is_wrapper(r, file, obj, wrapper_short))
}

fn enclosing_lambda_return(ret: Node<'_>) -> bool {
    let mut cur = ret.parent();
    while let Some(a) = cur {
        match a.kind() {
            "lambda_expression" => return true,
            "method_declaration" | "constructor_declaration" | "class_body" => return false,
            _ => cur = a.parent(),
        }
    }
    false
}

/// Conservative check for `MethodCallUtils.isNecessaryForSurroundingMethodCall`:
/// returns `true` only if the surrounding call has another same-arity overload whose
/// parameter at `arg_index` differs in type (e.g., `int` vs `Object` / `Integer`),
/// or if the surrounding call cannot be inspected.
fn surrounding_call_may_be_overloaded(
    r: &mut Resolver<'_>,
    file: u32,
    args_list: Node<'_>,
    arg_expr: Node<'_>,
    text: &str,
) -> bool {
    let Some(call) = args_list.parent() else {
        return true;
    };
    let args: Vec<_> = children(args_list).collect();
    let arity = args.len();
    let Some(arg_index) = args.iter().position(|&a| a == arg_expr) else {
        return true;
    };
    let Some(name_node) = (match call.kind() {
        "method_invocation" => call.child_by_field_name("name"),
        _ => return true,
    }) else {
        return true;
    };
    let name = &text[name_node.byte_range()];
    let Some(site) = r.db.reference_at(file, name_node.start_byte() as u32) else {
        return true;
    };
    if let Some(def) = r.definition(site) {
        let Some(owner) = r.db.owner_type(def.symbol) else {
            return true;
        };
        let selected_param_ty = param_type_at(&r.db.symbol(def.symbol).params, arg_index);
        let selected_is_prim = is_primitive_type_name(selected_param_ty);
        let conflict = r.db.unit(owner.file).symbols.iter().any(|s| {
            s.owner == Some(owner.local)
                && s.kind == rivo_syntax::Kind::Method
                && s.name == name
                && (s.params.len() == arity
                    || (s.params.last().is_some_and(|p| p.ty.ends_with("..."))
                        && arity + 1 >= s.params.len()))
                && is_primitive_type_name(param_type_at(&s.params, arg_index)) != selected_is_prim
                && other_args_compatible(r, file, &args, arg_index, &s.params)
        });
        return conflict;
    }
    // Unresolved workspace method (e.g. varargs overload like `validIndex(..., Object...)`):
    // inspect all compatible overloads on the receiver/enclosing class in the workspace DB.
    if let Some(owner) = workspace_call_owner(r, file, site) {
        let matching: Vec<_> =
            r.db.unit(owner.file)
                .symbols
                .iter()
                .filter(|s| {
                    s.owner == Some(owner.local)
                        && s.kind == rivo_syntax::Kind::Method
                        && s.name == name
                        && (s.params.len() == arity
                            || (s.params.last().is_some_and(|p| p.ty.ends_with("..."))
                                && arity + 1 >= s.params.len()))
                        && other_args_compatible(r, file, &args, arg_index, &s.params)
                })
                .collect();
        if !matching.is_empty() {
            let first_prim = is_primitive_type_name(param_type_at(&matching[0].params, arg_index));
            let all_same_kind = matching
                .iter()
                .all(|s| is_primitive_type_name(param_type_at(&s.params, arg_index)) == first_prim);
            if all_same_kind {
                return false;
            }
        }
    }
    // Check JDK platform methods (e.g. `DateFormat.getTimeInstance(int, Locale)` or
    // `String.format(String, Object...)`): safe unless matching overloads disagree on
    // primitive vs reference type at `arg_index`.
    if let Some(recv) = r.receiver_type(site) {
        let raw_cls = recv.split('<').next().unwrap_or(&recv).trim();
        let fqn = resolve_platform_class(r, file, raw_cls);
        if let Some(cls) = rivo_java_se::generics::class(&fqn, None) {
            let matching: Vec<_> = cls
                .methods(name)
                .filter_map(|m| {
                    let sig = m.signature()?;
                    if sig.inputs.len() == arity || (m.varargs && arity + 1 >= sig.inputs.len()) {
                        Some((m.varargs, sig))
                    } else {
                        None
                    }
                })
                .collect();
            if !matching.is_empty() {
                let first_prim = jdk_param_is_primitive(matching[0].1, matching[0].0, arg_index);
                let all_same_kind = matching
                    .iter()
                    .all(|(v, sig)| jdk_param_is_primitive(sig, *v, arg_index) == first_prim);
                if all_same_kind {
                    return false;
                }
            }
        }
    }
    true
}

fn resolve_platform_class(r: &Resolver<'_>, file: u32, raw_cls: &str) -> String {
    if raw_cls.contains('.') {
        return raw_cls.to_owned();
    }
    let unit = r.db.unit(file);
    for imp in &unit.imports {
        if !imp.is_static
            && imp
                .path
                .rsplit('.')
                .next()
                .is_some_and(|last| last == raw_cls)
        {
            return imp.path.clone();
        }
    }
    if rivo_java_se::is_platform_type(raw_cls) {
        return format!("java.lang.{raw_cls}");
    }
    for imp in &unit.imports {
        if !imp.is_static
            && let Some(pkg) = imp.path.strip_suffix(".*")
        {
            let cand = format!("{pkg}.{raw_cls}");
            if rivo_java_se::generics::class(&cand, None).is_some() {
                return cand;
            }
        }
    }
    raw_cls.to_owned()
}

fn jdk_param_is_primitive(
    sig: &rivo_java_se::generics::Signature,
    varargs: bool,
    idx: usize,
) -> bool {
    let param = if let Some(p) = sig.inputs.get(idx) {
        p
    } else if varargs {
        let Some(last) = sig.inputs.last() else {
            return false;
        };
        last
    } else {
        return false;
    };
    let is_array = param.dimensions > 0;
    if varargs && idx + 1 >= sig.inputs.len() {
        param.dimensions == 1 && is_primitive_type_name(&param.name)
    } else {
        !is_array && is_primitive_type_name(&param.name)
    }
}

fn workspace_call_owner(
    r: &mut Resolver<'_>,
    file: u32,
    site: rivo_java::RefId,
) -> Option<rivo_java::SymbolId> {
    if let Some(recv) = r.receiver_type(site) {
        let raw_cls = recv.split('<').next().unwrap_or(&recv).trim();
        let owner_sym = r.db.reference(site).owner();
        let fqn = r.type_name(
            rivo_java::SymbolId {
                file,
                local: owner_sym.unwrap_or(0),
            },
            raw_cls,
        );
        if let [one] = r.db.types_named(&fqn) {
            return Some(*one);
        }
        if let [one] = r.db.types_named(raw_cls) {
            return Some(*one);
        }
    }
    let owner_local = r.db.reference(site).owner()?;
    r.db.owner_type(rivo_java::SymbolId {
        file,
        local: owner_local,
    })
}

/// Checks whether the other arguments (excluding `skip_idx`) of a call can even
/// be passed to a candidate overload `params` (rejecting e.g. `null` for primitive
/// parameters, or `Object[]` for `int[]` / `long[]` / `boolean[]` parameters).
fn other_args_compatible(
    r: &mut Resolver<'_>,
    file: u32,
    args: &[Node<'_>],
    skip_idx: usize,
    params: &[rivo_syntax::Parameter],
) -> bool {
    for (i, &arg_node) in args.iter().enumerate() {
        if i == skip_idx {
            continue;
        }
        let param_ty = param_type_at(params, i)
            .split('<')
            .next()
            .unwrap_or("")
            .trim();
        if param_ty.is_empty() {
            return false;
        }
        let arg = unparen(arg_node);
        if arg.kind() == "null_literal" {
            if is_primitive_type_name(param_ty) {
                return false;
            }
            continue;
        }
        let param_dims = param_ty.matches("[]").count();
        let param_base = param_ty.trim_end_matches("[]");
        if param_dims > 0 && is_primitive_type_name(param_base) {
            // Candidate expects a primitive array (e.g. `int[]`); reject if argument is
            // known to be a different array type (e.g. `Object[]` or `long[]`).
            let anchor = match arg.kind() {
                "method_invocation" => arg.child_by_field_name("name").unwrap_or(arg),
                "field_access" => arg.child_by_field_name("field").unwrap_or(arg),
                _ => arg,
            };
            if let Some(arg_ty) =
                r.db.reference_at(file, anchor.start_byte() as u32)
                    .and_then(|s| r.inferred_type(s))
            {
                let arg_base = arg_ty
                    .split('<')
                    .next()
                    .unwrap_or(&arg_ty)
                    .trim_end_matches("[]");
                if arg_base != param_base {
                    return false;
                }
            }
        }
    }
    true
}

fn param_type_at(params: &[rivo_syntax::Parameter], idx: usize) -> &str {
    if let Some(p) = params.get(idx) {
        p.ty.trim_end_matches("...")
    } else if let Some(last) = params.last().filter(|p| p.ty.ends_with("...")) {
        last.ty.trim_end_matches("...")
    } else {
        ""
    }
}

fn receiver_is_wrapper(
    r: &mut Resolver<'_>,
    file: u32,
    obj: Node<'_>,
    wrapper_short: &str,
) -> bool {
    let anchor = match obj.kind() {
        "method_invocation" => obj.child_by_field_name("name").unwrap_or(obj),
        "field_access" => obj.child_by_field_name("field").unwrap_or(obj),
        _ => obj,
    };
    r.db.reference_at(file, anchor.start_byte() as u32)
        .and_then(|site| r.inferred_type(site))
        .is_some_and(|ty| ty.rsplit('.').next() == Some(wrapper_short))
}
