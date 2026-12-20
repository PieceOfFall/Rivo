//! Shared recognition of Java nullability annotations and `NullableProblems`
//! override checks matching IDEA's `NullableStuffInspectionBase`.
use crate::{Collector, Severity, flow::children, source::unparen};
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_java::{Resolver, SymbolId, annotations};
use rivo_syntax::{Annotation, Kind, Unit};
use std::collections::HashMap;
use tree_sitter::Node;

const RULE: &str = "NullableProblems";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Nullability {
    Nullable,
    NonNull,
}

pub(super) fn declared(unit: &Unit, attr: &Annotation) -> Option<Nullability> {
    match annotations::imported(unit, &attr.name) {
        "org.jetbrains.annotations.Nullable"
        | "org.springframework.lang.Nullable"
        | "org.jspecify.annotations.Nullable"
        | "javax.annotation.Nullable"
        | "javax.annotation.CheckForNull"
        | "jakarta.annotation.Nullable" => Some(Nullability::Nullable),
        "org.jetbrains.annotations.NotNull"
        | "org.springframework.lang.NonNull"
        | "org.jspecify.annotations.NonNull"
        | "jakarta.annotation.Nonnull" => Some(Nullability::NonNull),
        "javax.annotation.Nonnull" if attr.args.trim().is_empty() => Some(Nullability::NonNull),
        _ => None,
    }
}

fn outer_type_annotations(unit: &Unit, at: rivo_syntax::Span) -> impl Iterator<Item = &Annotation> {
    unit.type_annotations(at)
        .into_iter()
        .flat_map(|ta| ta.explicit.iter())
        .filter(|(depth, _)| *depth == 0)
        .map(|(_, attr)| attr)
}

fn direct_non_null_name(
    unit: &Unit,
    attrs: &[Annotation],
    at: rivo_syntax::Span,
) -> Option<String> {
    for attr in attrs.iter().chain(outer_type_annotations(unit, at)) {
        if declared(unit, attr) == Some(Nullability::NonNull) {
            let simple = attr
                .name
                .rsplit('.')
                .next()
                .unwrap_or(&attr.name)
                .to_owned();
            return Some(simple);
        }
    }
    None
}

fn direct_nullable_name(
    unit: &Unit,
    attrs: &[Annotation],
    at: rivo_syntax::Span,
) -> Option<String> {
    for attr in attrs.iter().chain(outer_type_annotations(unit, at)) {
        if declared(unit, attr) == Some(Nullability::Nullable) {
            let simple = attr
                .name
                .rsplit('.')
                .next()
                .unwrap_or(&attr.name)
                .to_owned();
            return Some(simple);
        }
    }
    None
}

fn has_any_nullability(unit: &Unit, attrs: &[Annotation], at: rivo_syntax::Span) -> bool {
    attrs
        .iter()
        .chain(outer_type_annotations(unit, at))
        .any(|a| declared(unit, a).is_some())
}

fn is_primitive_or_void(ty: &str) -> bool {
    matches!(
        ty.trim(),
        "void" | "boolean" | "byte" | "short" | "char" | "int" | "long" | "float" | "double"
    )
}

/// Mirrors `NullableStuffInspectionBase.checkSupers` & `checkParameters`:
/// flags unannotated methods / parameters overriding a super-method / parameter
/// annotated with `@NullMarked`, `@NotNull`, `@NonNull`, `@NonNullApi`, etc.
pub(super) fn check_overrides(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    classpath: &CheckClasspath,
    file: u32,
    root: Node<'_>,
    text: &str,
) -> Result<()> {
    if report
        .profile
        .level(RULE, Severity::Warning)
        .is_none_or(|s| s < report.minimum)
    {
        return Ok(());
    }
    let db = r.db;
    let unit = db.unit(file);
    let mut pkg_cache: HashMap<u32, Option<String>> = HashMap::new();
    for (n, s) in unit.symbols.iter().enumerate() {
        if n % 32 == 0 {
            report.budget.check()?;
        }
        if s.kind != Kind::Method || s.has_flag("private") || s.has_flag("static") {
            continue;
        }
        let id = SymbolId {
            file,
            local: n as u32,
        };
        if report.suppressed(s.at.start as usize, RULE) {
            continue;
        }
        if db.owner_type(id).is_none() || report.suppressed(s.at.start as usize, RULE) {
            continue;
        }
        // Find super-methods in `db` (which includes loaded binary super-interfaces/classes).
        let supers: Vec<SymbolId> = db
            .named(&s.name)
            .iter()
            .copied()
            .filter(|&other| other != id && r.overrides(id, other))
            .collect();
        if supers.is_empty() {
            continue;
        }
        let own_default = r.null_default(id, &|fqn| classpath.contains_class(fqn));
        // Check return type override (IDEA `isNonAnnotatedOverridingNotNull` & `isNullableOverridingNotNull`).
        if !is_primitive_or_void(&s.ty) {
            if let Some(sub_nullable) = direct_nullable_name(unit, &s.annotations, s.at) {
                for &sup in &supers {
                    if let Some(sup_nn) =
                        super_method_non_null(r, classpath, report, &mut pkg_cache, sup)?
                    {
                        let at = report.lines.position(s.at.start as usize)?;
                        report.add(
                            at,
                            Severity::Warning,
                            Some(RULE),
                            format!(
                                "Method annotated with @{sub_nullable} must not override @{sup_nn} method"
                            ),
                        );
                        break;
                    }
                }
            } else if !has_any_nullability(unit, &s.annotations, s.at)
                && !own_default.is_some_and(|d| d != annotations::NullDefault::ParametersNonNull)
            {
                for &sup in &supers {
                    if let Some(anno) =
                        super_method_non_null(r, classpath, report, &mut pkg_cache, sup)?
                    {
                        let at = report.lines.position(s.at.start as usize)?;
                        report.add(
                            at,
                            Severity::Warning,
                            Some(RULE),
                            format!("Not annotated method overrides method annotated with @{anno}"),
                        );
                        break;
                    }
                }
            }
        }
        // Check parameter overrides (IDEA `findNotNullSuperForNonAnnotatedParameter`:
        // respects inferred `@NotNull` on the overriding parameter via `hasNullability`!).
        if own_default.is_some() {
            continue;
        }
        let body =
            crate::declarations::declaration(root, s).and_then(|d| d.child_by_field_name("body"));
        for (idx, param) in s.params.iter().enumerate() {
            if is_primitive_or_void(&param.ty)
                || has_any_nullability(unit, unit.parameter_annotations(param), param.at)
            {
                continue;
            }
            if let Some(body_node) = body
                && parameter_inferred_not_null(body_node, &param.name, text)
            {
                continue;
            }
            for &sup in &supers {
                if let Some(anno) =
                    super_param_non_null(r, classpath, report, &mut pkg_cache, sup, idx)?
                {
                    let at = report.lines.position(param.at.start as usize)?;
                    report.add(
                        at,
                        Severity::Warning,
                        Some(RULE),
                        format!("Not annotated parameter overrides @{anno} parameter"),
                    );
                    break;
                }
            }
        }
    }
    Ok(())
}

fn container_non_null(
    r: &Resolver<'_>,
    classpath: &CheckClasspath,
    report: &Collector<'_>,
    pkg_cache: &mut HashMap<u32, Option<String>>,
    id: SymbolId,
    parameter: bool,
) -> Result<Option<String>> {
    if let Some(default) = r.null_default(id, &|fqn| classpath.contains_class(fqn)) {
        return Ok(default.non_null_name(parameter).map(str::to_owned));
    }
    // A source declaration cannot acquire the defaults of an unrelated
    // dependency that happens to export the same package.
    if r.db.unit(id.file).binary_version.is_none() {
        return Ok(None);
    }
    let Some(owner) = r.db.owner_type(id) else {
        return Ok(None);
    };
    if let std::collections::hash_map::Entry::Vacant(e) = pkg_cache.entry(id.file) {
        e.insert(classpath.package_nullability(&r.db.fqn(owner), report.budget)?);
    }
    Ok(pkg_cache[&id.file]
        .clone()
        .filter(|name| parameter || name != "ParametersAreNonnullByDefault"))
}

fn super_method_non_null(
    r: &Resolver<'_>,
    classpath: &CheckClasspath,
    report: &Collector<'_>,
    pkg_cache: &mut HashMap<u32, Option<String>>,
    sup: SymbolId,
) -> Result<Option<String>> {
    let db = r.db;
    let unit = db.unit(sup.file);
    let sym = db.symbol(sup);
    if is_primitive_or_void(&sym.ty) {
        return Ok(None);
    }
    if direct_nullable_name(unit, &sym.annotations, sym.at).is_some() {
        return Ok(None);
    }
    if let Some(anno) = direct_non_null_name(unit, &sym.annotations, sym.at) {
        return Ok(Some(anno));
    }
    container_non_null(r, classpath, report, pkg_cache, sup, false)
}

fn super_param_non_null(
    r: &Resolver<'_>,
    classpath: &CheckClasspath,
    report: &Collector<'_>,
    pkg_cache: &mut HashMap<u32, Option<String>>,
    sup: SymbolId,
    idx: usize,
) -> Result<Option<String>> {
    let db = r.db;
    let unit = db.unit(sup.file);
    let sym = db.symbol(sup);
    let Some(param) = sym.params.get(idx) else {
        return Ok(None);
    };
    if is_primitive_or_void(&param.ty) {
        return Ok(None);
    }
    let p_annos = unit.parameter_annotations(param);
    if direct_nullable_name(unit, p_annos, param.at).is_some() {
        return Ok(None);
    }
    if let Some(anno) = direct_non_null_name(unit, p_annos, param.at) {
        return Ok(Some(anno));
    }
    container_non_null(r, classpath, report, pkg_cache, sup, true)
}

/// Lightweight port of IDEA's `ParameterNullityInferenceKt` for top-level
/// unconditional dereferences in a method body (matching `hasNullability`).
fn parameter_inferred_not_null(body: Node<'_>, name: &str, text: &str) -> bool {
    for stmt in children(body) {
        match stmt.kind() {
            "local_variable_declaration" => {
                let mut cursor = stmt.walk();
                for ch in stmt.named_children(&mut cursor) {
                    if ch.kind() == "variable_declarator"
                        && let Some(val) = ch.child_by_field_name("value")
                    {
                        if expr_dereferences(val, name, text) {
                            return true;
                        }
                        if expr_may_reassign(val, name, text) {
                            return false;
                        }
                    }
                }
            }
            "expression_statement" => {
                if let Some(expr) = children(stmt).next() {
                    if expr_dereferences(expr, name, text) {
                        return true;
                    }
                    if expr_may_reassign(expr, name, text) {
                        return false;
                    }
                }
            }
            "return_statement" => {
                if let Some(expr) = children(stmt).next() {
                    return expr_dereferences(expr, name, text);
                }
                return false;
            }
            "throw_statement" => {
                if let Some(expr) = children(stmt).next() {
                    let e = unparen(expr);
                    return (e.kind() == "identifier" && &text[e.byte_range()] == name)
                        || expr_dereferences(e, name, text);
                }
                return false;
            }
            "synchronized_statement" => {
                if let Some(lock) = stmt.child_by_field_name("lock").map(unparen)
                    && ((lock.kind() == "identifier" && &text[lock.byte_range()] == name)
                        || expr_dereferences(lock, name, text))
                {
                    return true;
                }
                return false;
            }
            "if_statement" => {
                if let Some(cond) = stmt.child_by_field_name("condition")
                    && expr_dereferences(cond, name, text)
                {
                    return true;
                }
                return false;
            }
            // Stop at any control-flow branch or loop.
            _ => return false,
        }
    }
    false
}

fn expr_dereferences(node: Node<'_>, name: &str, text: &str) -> bool {
    let node = unparen(node);
    match node.kind() {
        "method_invocation" => {
            if let Some(obj) = node.child_by_field_name("object").map(unparen) {
                if obj.kind() == "identifier" && &text[obj.byte_range()] == name {
                    return true;
                }
                if expr_dereferences(obj, name, text) {
                    return true;
                }
            }
            if let Some(args) = node.child_by_field_name("arguments") {
                for arg in children(args) {
                    if expr_dereferences(arg, name, text) {
                        return true;
                    }
                }
            }
            false
        }
        "field_access" => {
            if let Some(obj) = node.child_by_field_name("object").map(unparen) {
                if obj.kind() == "identifier" && &text[obj.byte_range()] == name {
                    return true;
                }
                return expr_dereferences(obj, name, text);
            }
            false
        }
        "array_access" => {
            if let Some(arr) = node.child_by_field_name("array").map(unparen) {
                if arr.kind() == "identifier" && &text[arr.byte_range()] == name {
                    return true;
                }
                if expr_dereferences(arr, name, text) {
                    return true;
                }
            }
            node.child_by_field_name("index")
                .is_some_and(|i| expr_dereferences(i, name, text))
        }
        "binary_expression" => {
            let op = node
                .child_by_field_name("operator")
                .map_or("", |n| n.kind());
            if let Some(left) = node.child_by_field_name("left")
                && expr_dereferences(left, name, text)
            {
                return true;
            }
            if !matches!(op, "&&" | "||")
                && let Some(right) = node.child_by_field_name("right")
                && expr_dereferences(right, name, text)
            {
                return true;
            }
            false
        }
        "unary_expression" | "cast_expression" => {
            children(node).any(|ch| expr_dereferences(ch, name, text))
        }
        "assignment_expression" => node
            .child_by_field_name("right")
            .is_some_and(|rhs| expr_dereferences(rhs, name, text)),
        "ternary_expression" => node
            .child_by_field_name("condition")
            .is_some_and(|c| expr_dereferences(c, name, text)),
        _ => false,
    }
}

fn expr_may_reassign(node: Node<'_>, name: &str, text: &str) -> bool {
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        if cur.kind() == "assignment_expression"
            && let Some(lhs) = cur.child_by_field_name("left").map(unparen)
            && lhs.kind() == "identifier"
            && &text[lhs.byte_range()] == name
        {
            return true;
        }
        let mut cursor = cur.walk();
        for ch in cur.named_children(&mut cursor) {
            stack.push(ch);
        }
    }
    false
}
