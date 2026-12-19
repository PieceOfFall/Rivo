//! Mirrors IDEA's `WrapperTypeMayBePrimitiveInspection`: flags local variables
//! declared with a primitive wrapper type when unboxing reduces boxing/unboxing
//! operations without changing semantics or risking `NullPointerException`.
use super::warn;
use crate::{Collector, flow::children, source::unparen};
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

pub(super) const RULE: &str = "WrapperTypeMayBePrimitive";

const IN_LOOP_MULTIPLIER: i32 = 10;

pub(super) fn check_body(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    body: Node<'_>,
    enclosing_return_primitive: Option<bool>,
    text: &str,
) -> Result<()> {
    let mut stack = vec![body];
    while let Some(node) = stack.pop() {
        if matches!(
            node.kind(),
            "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "annotation_type_declaration"
        ) {
            continue;
        }
        if node.kind() == "local_variable_declaration" {
            check_local_decl(report, r, file, node, enclosing_return_primitive, text)?;
        }
        let mut cursor = node.walk();
        for ch in node.named_children(&mut cursor) {
            stack.push(ch);
        }
    }
    Ok(())
}

fn check_local_decl(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    decl: Node<'_>,
    enclosing_return_primitive: Option<bool>,
    text: &str,
) -> Result<()> {
    let Some(ty_node) = decl.child_by_field_name("type") else {
        return Ok(());
    };
    let ty_txt = text[ty_node.byte_range()].trim();
    let Some(wrapper_fqn) = wrapper_fqn(ty_txt) else {
        return Ok(());
    };
    let mut declarators = Vec::new();
    let mut dc = decl.walk();
    for ch in decl.named_children(&mut dc) {
        if ch.kind() == "variable_declarator" {
            declarators.push(ch);
        }
    }
    if declarators.len() != 1 {
        return Ok(());
    }
    let declarator = declarators[0];
    let Some(name_node) = declarator.child_by_field_name("name") else {
        return Ok(());
    };
    let var_name = &text[name_node.byte_range()];
    let Some(scope) = decl.parent() else {
        return Ok(());
    };
    let mut diff = 0i32;
    if let Some(init) = declarator.child_by_field_name("value") {
        let Some(delta) = check_assigned_expr(r, file, init, wrapper_fqn, text) else {
            return Ok(());
        };
        diff += delta;
    }
    let mut has_refs = false;
    let decl_end = decl.end_byte();
    let mut ok = true;
    scan_references(
        r,
        file,
        scope,
        decl_end,
        var_name,
        wrapper_fqn,
        enclosing_return_primitive,
        text,
        &mut has_refs,
        &mut diff,
        &mut ok,
    );
    if ok && has_refs && diff < 0 {
        warn(
            report,
            decl,
            text,
            ty_node.start_byte(),
            RULE,
            "Type may be primitive".to_owned(),
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn scan_references(
    r: &mut Resolver<'_>,
    file: u32,
    scope: Node<'_>,
    decl_end: usize,
    var_name: &str,
    wrapper_fqn: &str,
    enclosing_return_primitive: Option<bool>,
    text: &str,
    has_refs: &mut bool,
    diff: &mut i32,
    ok: &mut bool,
) {
    let mut stack = vec![(scope, false)];
    while let Some((node, in_loop)) = stack.pop() {
        if !*ok {
            return;
        }
        if node.end_byte() <= decl_end {
            continue;
        }
        if matches!(
            node.kind(),
            "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration"
                | "lambda_expression"
        ) {
            if contains_ident(node, var_name, text) {
                *ok = false;
            }
            continue;
        }
        if node.kind() == "identifier"
            && node.start_byte() >= decl_end
            && &text[node.byte_range()] == var_name
            && is_variable_reference(node)
        {
            *has_refs = true;
            let Some(mut impact) =
                reference_impact(r, file, node, wrapper_fqn, enclosing_return_primitive, text)
            else {
                *ok = false;
                return;
            };
            if in_loop {
                impact *= IN_LOOP_MULTIPLIER;
            }
            *diff += impact;
            continue;
        }
        let child_in_loop = in_loop
            || matches!(
                node.kind(),
                "for_statement" | "enhanced_for_statement" | "while_statement" | "do_statement"
            );
        let mut cursor = node.walk();
        for ch in node.named_children(&mut cursor) {
            stack.push((ch, child_in_loop));
        }
    }
}

fn is_variable_reference(ident: Node<'_>) -> bool {
    let Some(parent) = ident.parent() else {
        return false;
    };
    match parent.kind() {
        "variable_declarator" => parent.child_by_field_name("name") != Some(ident),
        "field_access" => parent.child_by_field_name("field") != Some(ident),
        "method_invocation" => parent.child_by_field_name("name") != Some(ident),
        "type_identifier"
        | "scoped_type_identifier"
        | "labeled_statement"
        | "break_statement"
        | "continue_statement"
        | "formal_parameter"
        | "catch_formal_parameter" => false,
        _ => true,
    }
}

fn reference_impact(
    r: &mut Resolver<'_>,
    file: u32,
    ident: Node<'_>,
    wrapper_fqn: &str,
    enclosing_return_primitive: Option<bool>,
    text: &str,
) -> Option<i32> {
    let mut cur = ident;
    while let Some(p) = cur.parent() {
        if p.kind() == "parenthesized_expression" {
            cur = p;
        } else {
            break;
        }
    }
    let parent = cur.parent()?;
    match parent.kind() {
        "method_invocation" if parent.child_by_field_name("object") == Some(cur) => {
            let name = parent
                .child_by_field_name("name")
                .map(|n| &text[n.byte_range()])?;
            let arg_count = parent
                .child_by_field_name("arguments")
                .map_or(0, |a| children(a).count());
            if arg_count == 0
                && matches!(
                    name,
                    "toString"
                        | "hashCode"
                        | "isInfinite"
                        | "isNaN"
                        | "byteValue"
                        | "shortValue"
                        | "intValue"
                        | "longValue"
                        | "floatValue"
                        | "doubleValue"
                )
            {
                Some(0)
            } else {
                None
            }
        }
        "synchronized_statement" | "instanceof_expression" => None,
        "assignment_expression" => {
            if parent.child_by_field_name("left") == Some(cur) {
                let rhs = parent.child_by_field_name("right")?;
                let op = parent.child_by_field_name("operator")?.kind();
                let rhs_delta = check_assigned_expr(r, file, rhs, wrapper_fqn, text)?;
                let op_delta = if op == "=" { -1 } else { -2 };
                Some(rhs_delta + op_delta)
            } else {
                let lhs = parent.child_by_field_name("left")?;
                let lhs_ty = expr_type_kind(r, file, lhs, text);
                match lhs_ty {
                    TypeKind::Primitive => Some(-1),
                    TypeKind::String => Some(0),
                    _ => Some(1),
                }
            }
        }
        "binary_expression" => {
            let op = parent.child_by_field_name("operator")?.kind();
            let other = if parent.child_by_field_name("left") == Some(cur) {
                parent.child_by_field_name("right")?
            } else {
                parent.child_by_field_name("left")?
            };
            let other = unparen(other);
            if other.kind() == "null_literal" {
                return None;
            }
            if op == "+" && expr_type_kind(r, file, other, text) == TypeKind::String {
                return Some(0);
            }
            match expr_type_kind(r, file, other, text) {
                TypeKind::Primitive => Some(-1),
                _ => match op {
                    "==" | "!=" => Some(-1),
                    "<" | "<=" | ">" | ">=" => Some(0),
                    _ => Some(1),
                },
            }
        }
        "unary_expression" | "update_expression" => Some(-1),
        "return_statement" => match enclosing_return_primitive {
            Some(true) => Some(-1),
            Some(false) => Some(1),
            None => Some(0),
        },
        "argument_list" => {
            let call = parent.parent()?;
            if call.kind() != "method_invocation" {
                return None;
            }
            let args: Vec<_> = children(parent).collect();
            let arg_idx = args.iter().position(|&a| a == cur)?;
            let name_node = call.child_by_field_name("name")?;
            let site = r.db.reference_at(file, name_node.start_byte() as u32)?;
            if let Some(def) = r.definition(site) {
                let sym = r.db.symbol(def.symbol);
                let p_idx = arg_idx.min(sym.params.len().saturating_sub(1));
                let param = sym.params.get(p_idx)?;
                // Guard `changedCallResolvesToSameMethod`: abort if owner has another
                // overload with same arity (e.g. `List.remove(Object)` vs `List.remove(int)`).
                if let Some(owner) = r.db.owner_type(def.symbol) {
                    let overloaded = r.db.named(&sym.name).iter().any(|&other| {
                        other != def.symbol
                            && r.db.owner_type(other) == Some(owner)
                            && r.db.symbol(other).params.len() == sym.params.len()
                    });
                    if overloaded {
                        return None;
                    }
                }
                return Some(if is_primitive_name(&param.ty) { -1 } else { 1 });
            }
            if let Some(api) = r.api_method(site, None) {
                // Conservatively avoid overload-sensitive JDK calls like `List.remove(Object)`.
                if api.name == "remove" && api.params.len() == 1 {
                    return None;
                }
                let p_idx = arg_idx.min(api.params.len().saturating_sub(1));
                let param = api.params.get(p_idx)?;
                return Some(if is_primitive_name(param) { -1 } else { 1 });
            }
            None
        }
        "if_statement" | "while_statement" | "do_statement" => Some(-1),
        "ternary_expression" if parent.child_by_field_name("condition") == Some(cur) => Some(-1),
        _ => Some(0),
    }
}

fn check_assigned_expr(
    r: &mut Resolver<'_>,
    file: u32,
    expr: Node<'_>,
    wrapper_fqn: &str,
    text: &str,
) -> Option<i32> {
    let expr = unparen(expr);
    if expr.kind() == "null_literal" {
        return None;
    }
    if expr_type_kind(r, file, expr, text) == TypeKind::Primitive {
        return Some(-1);
    }
    if is_value_of_string(expr, wrapper_fqn, text) {
        return Some(-1);
    }
    None
}

fn is_value_of_string(expr: Node<'_>, wrapper_fqn: &str, text: &str) -> bool {
    if wrapper_fqn == "java.lang.Character" || expr.kind() != "method_invocation" {
        return false;
    }
    let Some(name) = expr.child_by_field_name("name") else {
        return false;
    };
    if &text[name.byte_range()] != "valueOf" {
        return false;
    }
    let Some(obj) = expr.child_by_field_name("object") else {
        return false;
    };
    let obj_txt = text[obj.byte_range()].trim();
    let short = wrapper_fqn.rsplit('.').next().unwrap_or(wrapper_fqn);
    if obj_txt != short && obj_txt != wrapper_fqn {
        return false;
    }
    expr.child_by_field_name("arguments")
        .is_some_and(|a| children(a).count() == 1)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TypeKind {
    Primitive,
    String,
    Other,
}

fn expr_type_kind(r: &mut Resolver<'_>, file: u32, expr: Node<'_>, text: &str) -> TypeKind {
    let expr = unparen(expr);
    match expr.kind() {
        "decimal_integer_literal"
        | "hex_integer_literal"
        | "octal_integer_literal"
        | "binary_integer_literal"
        | "decimal_floating_point_literal"
        | "hex_floating_point_literal"
        | "character_literal"
        | "true"
        | "false"
        | "unary_expression"
        | "update_expression"
        | "instanceof_expression" => TypeKind::Primitive,
        "string_literal" | "text_block" => TypeKind::String,
        "cast_expression" => expr
            .child_by_field_name("type")
            .map_or(TypeKind::Other, |t| {
                classify_type_name(&text[t.byte_range()])
            }),
        "binary_expression" => {
            let op = expr
                .child_by_field_name("operator")
                .map_or("", |n| n.kind());
            if op == "+" {
                let l = expr
                    .child_by_field_name("left")
                    .map_or(TypeKind::Other, |n| expr_type_kind(r, file, n, text));
                let ri = expr
                    .child_by_field_name("right")
                    .map_or(TypeKind::Other, |n| expr_type_kind(r, file, n, text));
                if l == TypeKind::String || ri == TypeKind::String {
                    return TypeKind::String;
                }
            }
            TypeKind::Primitive
        }
        // JLS 15.25.2: conditional with one primitive numeric/boolean branch and one
        // matching wrapper branch unboxes to the primitive type!
        "ternary_expression" => {
            let con = expr
                .child_by_field_name("consequence")
                .map_or(TypeKind::Other, |n| expr_type_kind(r, file, n, text));
            let alt = expr
                .child_by_field_name("alternative")
                .map_or(TypeKind::Other, |n| expr_type_kind(r, file, n, text));
            if con == TypeKind::Primitive || alt == TypeKind::Primitive {
                TypeKind::Primitive
            } else if con == TypeKind::String && alt == TypeKind::String {
                TypeKind::String
            } else {
                TypeKind::Other
            }
        }
        _ => {
            let anchor = match expr.kind() {
                "method_invocation" => expr.child_by_field_name("name").unwrap_or(expr),
                "field_access" => expr.child_by_field_name("field").unwrap_or(expr),
                _ => expr,
            };
            r.db.reference_at(file, anchor.start_byte() as u32)
                .and_then(|site| r.inferred_type(site))
                .map_or(TypeKind::Other, |ty| classify_type_name(&ty))
        }
    }
}

fn classify_type_name(ty: &str) -> TypeKind {
    let raw = ty.trim().split('<').next().unwrap_or(ty).trim();
    if is_primitive_name(raw) {
        TypeKind::Primitive
    } else if matches!(raw, "String" | "java.lang.String") {
        TypeKind::String
    } else {
        TypeKind::Other
    }
}

pub(super) fn is_primitive_name(ty: &str) -> bool {
    matches!(
        ty.trim(),
        "boolean" | "byte" | "short" | "char" | "int" | "long" | "float" | "double"
    )
}

fn wrapper_fqn(ty: &str) -> Option<&'static str> {
    match ty {
        "Boolean" | "java.lang.Boolean" => Some("java.lang.Boolean"),
        "Byte" | "java.lang.Byte" => Some("java.lang.Byte"),
        "Short" | "java.lang.Short" => Some("java.lang.Short"),
        "Character" | "java.lang.Character" => Some("java.lang.Character"),
        "Integer" | "java.lang.Integer" => Some("java.lang.Integer"),
        "Long" | "java.lang.Long" => Some("java.lang.Long"),
        "Float" | "java.lang.Float" => Some("java.lang.Float"),
        "Double" | "java.lang.Double" => Some("java.lang.Double"),
        _ => None,
    }
}

fn contains_ident(node: Node<'_>, name: &str, text: &str) -> bool {
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        if cur.kind() == "identifier" && &text[cur.byte_range()] == name {
            return true;
        }
        let mut cursor = cur.walk();
        for ch in cur.named_children(&mut cursor) {
            stack.push(ch);
        }
    }
    false
}
