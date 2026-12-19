//! Modifier and field-level core Java inspections modeled after IDEA's
//! `UnnecessaryModifierInspection`, `FinalStaticMethodInspection`,
//! `FieldMayBeFinalInspection`, and `MissingSerialAnnotationInspection`.
use super::warn;
use crate::Collector;
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

pub(super) const UNNECESSARY_MODIFIER: &str = "UnnecessaryModifier";
pub(super) const FINAL_STATIC_METHOD: &str = "FinalStaticMethod";
pub(super) const FIELD_MAY_BE_FINAL: &str = "FieldMayBeFinal";
pub(super) const MISSING_SERIAL: &str = "MissingSerialAnnotation";
pub(super) const PROTECTED_IN_FINAL: &str = "ProtectedMemberInFinalClass";
pub(super) const SAFE_VARARGS_REIFIABLE: &str = "SafeVarargsOnReifiableType";

fn modifier_nodes<'a>(node: Node<'a>) -> Vec<Node<'a>> {
    let mut cursor = node.walk();
    let Some(mods) = node
        .named_children(&mut cursor)
        .find(|c| c.kind() == "modifiers")
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut c2 = mods.walk();
    for ch in mods.children(&mut c2) {
        if !matches!(
            ch.kind(),
            "annotation" | "marker_annotation" | "line_comment" | "block_comment"
        ) && !ch.is_named()
        {
            out.push(ch);
        }
    }
    out
}

fn has_framework_annotation(node: Node<'_>, text: &str) -> bool {
    let mut cursor = node.walk();
    let Some(mods) = node
        .named_children(&mut cursor)
        .find(|c| c.kind() == "modifiers")
    else {
        return false;
    };
    let mut c2 = mods.walk();
    mods.named_children(&mut c2).any(|ch| {
        if !matches!(ch.kind(), "annotation" | "marker_annotation") {
            return false;
        }
        let name = ch
            .child_by_field_name("name")
            .map(|id| &text[id.byte_range()])
            .unwrap_or("");
        let short = name.rsplit('.').next().unwrap_or(name);
        !matches!(
            short,
            "SuppressWarnings" | "Deprecated" | "Nullable" | "NotNull" | "NonNull"
        )
    })
}

fn has_annotation_named(node: Node<'_>, text: &str, simple: &str) -> bool {
    let mut cursor = node.walk();
    let Some(mods) = node
        .named_children(&mut cursor)
        .find(|c| c.kind() == "modifiers")
    else {
        return false;
    };
    let mut c2 = mods.walk();
    mods.named_children(&mut c2).any(|ch| {
        matches!(ch.kind(), "annotation" | "marker_annotation")
            && ch
                .child_by_field_name("name")
                .map(|n| &text[n.byte_range()])
                .is_some_and(|raw| raw.rsplit('.').next() == Some(simple))
    })
}

fn enclosing_type_kind(node: Node<'_>) -> Option<&'static str> {
    let body = node.parent()?;
    let owner = body.parent()?;
    match owner.kind() {
        "interface_declaration" | "annotation_type_declaration" => Some("interface"),
        "enum_declaration" => Some("enum"),
        "class_declaration" => Some("class"),
        "record_declaration" => Some("record"),
        _ => None,
    }
}

pub(super) fn check_type(
    report: &mut Collector<'_>,
    node: Node<'_>,
    kind: &str,
    text: &str,
    level: Option<u16>,
) -> Result<()> {
    let parent_kind = enclosing_type_kind(node);
    let in_interface = parent_kind == Some("interface");
    let nested = parent_kind.is_some();
    let strictfp_redundant = level.is_some_and(|v| v >= 17);
    for m in modifier_nodes(node) {
        let kw = &text[m.byte_range()];
        let msg = match kw {
            "final" if kind == "record_declaration" => {
                Some("Modifier 'final' is redundant for records")
            }
            "abstract"
                if matches!(
                    kind,
                    "interface_declaration" | "annotation_type_declaration"
                ) =>
            {
                Some("Modifier 'abstract' is redundant for interfaces")
            }
            "static" if nested => match kind {
                "record_declaration" => Some("Modifier 'static' is redundant for inner records"),
                "interface_declaration" | "annotation_type_declaration" => {
                    Some("Modifier 'static' is redundant for inner interfaces")
                }
                "enum_declaration" => Some("Modifier 'static' is redundant for inner enums"),
                "class_declaration" if in_interface => {
                    Some("Modifier 'static' is redundant for inner classes of interfaces")
                }
                _ => None,
            },
            "public" if in_interface => {
                Some("Modifier 'public' is redundant for interface members")
            }
            "strictfp" if strictfp_redundant => {
                Some("Modifier 'strictfp' is redundant on Java 17 and later")
            }
            _ => None,
        };
        if let Some(description) = msg {
            warn(
                report,
                node,
                text,
                m.start_byte(),
                UNNECESSARY_MODIFIER,
                description.to_owned(),
            )?;
        }
    }
    Ok(())
}

pub(super) fn check_method(
    report: &mut Collector<'_>,
    node: Node<'_>,
    kind: &str,
    text: &str,
    level: Option<u16>,
    unnecessary: bool,
    final_static: bool,
) -> Result<()> {
    let mods = modifier_nodes(node);
    if mods.is_empty() {
        return Ok(());
    }
    let parent_kind = enclosing_type_kind(node);
    let strictfp_redundant = level.is_some_and(|v| v >= 17);
    let mut has_static = false;
    let mut has_abstract = false;
    let mut final_node = None;
    let mut protected_node = None;

    for &m in &mods {
        let kw = &text[m.byte_range()];
        match kw {
            "static" => has_static = true,
            "abstract" => has_abstract = true,
            "final" => final_node = Some(m),
            "protected" => protected_node = Some(m),
            _ => {}
        }
        if unnecessary {
            let msg = match kw {
                "strictfp" if strictfp_redundant => {
                    Some("Modifier 'strictfp' is redundant on Java 17 and later")
                }
                "private" if kind == "constructor_declaration" && parent_kind == Some("enum") => {
                    Some("Modifier 'private' is redundant for enum constructors")
                }
                "public" if parent_kind == Some("interface") => {
                    Some("Modifier 'public' is redundant for interface members")
                }
                "abstract" if parent_kind == Some("interface") && kind == "method_declaration" => {
                    Some("Modifier 'abstract' is redundant for interface methods")
                }
                _ => None,
            };
            if let Some(description) = msg {
                warn(
                    report,
                    node,
                    text,
                    m.start_byte(),
                    UNNECESSARY_MODIFIER,
                    description.to_owned(),
                )?;
            }
        }
    }

    if final_static
        && kind == "method_declaration"
        && has_static
        && !has_abstract
        && let Some(m) = final_node
    {
        warn(
            report,
            node,
            text,
            m.start_byte(),
            FINAL_STATIC_METHOD,
            "'static' method declared 'final'".to_owned(),
        )?;
    }

    // `ProtectedMemberInFinalClass`: `protected` constructor/non-overriding method inside a `final` class.
    if let Some(m) = protected_node
        && parent_kind == Some("class")
        && enclosing_class_is_final(node, text)
        && !has_annotation_named(node, text, "Override")
        && report
            .profile
            .level(PROTECTED_IN_FINAL, crate::Severity::Warning)
            .is_some_and(|s| s >= report.minimum)
    {
        warn(
            report,
            node,
            text,
            m.start_byte(),
            PROTECTED_IN_FINAL,
            "Class member declared 'protected' in 'final' class".to_owned(),
        )?;
    }

    // `SafeVarargsOnReifiableType`: `@SafeVarargs` on a method/constructor whose varargs
    // parameter has a primitive or non-parameterized reifiable element type (e.g. `int...`).
    if has_annotation_named(node, text, "SafeVarargs")
        && report
            .profile
            .level(SAFE_VARARGS_REIFIABLE, crate::Severity::Warning)
            .is_some_and(|s| s >= report.minimum)
        && let Some(spread) = last_spread_parameter(node)
        && is_reifiable_spread_type(spread, text)
    {
        let mut c = spread.walk();
        let at = spread
            .named_children(&mut c)
            .find(|n| n.kind() != "modifiers")
            .map(|n| n.start_byte())
            .unwrap_or_else(|| spread.start_byte());
        warn(
            report,
            node,
            text,
            at,
            SAFE_VARARGS_REIFIABLE,
            "@SafeVarargs is not applicable to reifiable types".to_owned(),
        )?;
    }
    Ok(())
}

fn enclosing_class_is_final(node: Node<'_>, text: &str) -> bool {
    let Some(body) = node.parent() else {
        return false;
    };
    let Some(cls) = body.parent().filter(|p| p.kind() == "class_declaration") else {
        return false;
    };
    modifier_nodes(cls)
        .iter()
        .any(|m| &text[m.byte_range()] == "final")
}

fn last_spread_parameter(node: Node<'_>) -> Option<Node<'_>> {
    let params = node.child_by_field_name("parameters")?;
    let mut c = params.walk();
    params
        .named_children(&mut c)
        .filter(|n| n.kind() == "spread_parameter")
        .last()
}

fn is_reifiable_spread_type(spread: Node<'_>, text: &str) -> bool {
    let mut c = spread.walk();
    for ch in spread.named_children(&mut c) {
        if matches!(
            ch.kind(),
            "integral_type" | "floating_point_type" | "boolean_type"
        ) {
            return true;
        }
        if ch.kind() == "type_identifier" {
            let raw = text[ch.byte_range()].trim();
            if matches!(
                raw,
                "String"
                    | "Object"
                    | "Integer"
                    | "Long"
                    | "Double"
                    | "Float"
                    | "Boolean"
                    | "Byte"
                    | "Short"
                    | "Character"
                    | "Number"
                    | "CharSequence"
            ) {
                return true;
            }
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_field(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    file: u32,
    node: Node<'_>,
    kind: &str,
    text: &str,
    level: Option<u16>,
    unnecessary: bool,
    may_be_final: bool,
    missing_serial: bool,
) -> Result<()> {
    let mods = modifier_nodes(node);
    let parent_kind = enclosing_type_kind(node);
    let mut has_private = false;
    let mut has_static = false;
    let mut has_final = false;
    let mut has_volatile = false;
    let mut transient_node = None;

    for &m in &mods {
        let kw = &text[m.byte_range()];
        match kw {
            "private" => has_private = true,
            "static" => has_static = true,
            "final" => has_final = true,
            "volatile" => has_volatile = true,
            "transient" => transient_node = Some(m),
            _ => {}
        }
        if unnecessary && (parent_kind == Some("interface") || kind == "constant_declaration") {
            let msg = match kw {
                "public" => Some("Modifier 'public' is redundant for interface members"),
                "static" => Some("Modifier 'static' is redundant for interface fields"),
                "final" => Some("Modifier 'final' is redundant for interface fields"),
                _ => None,
            };
            if let Some(description) = msg {
                warn(
                    report,
                    node,
                    text,
                    m.start_byte(),
                    UNNECESSARY_MODIFIER,
                    description.to_owned(),
                )?;
            }
        }
    }

    if unnecessary
        && has_static
        && parent_kind != Some("interface")
        && let Some(m) = transient_node
    {
        warn(
            report,
            node,
            text,
            m.start_byte(),
            UNNECESSARY_MODIFIER,
            "Modifier 'transient' is redundant for static fields".to_owned(),
        )?;
    }

    if kind != "field_declaration" {
        return Ok(());
    }

    // `MissingSerialAnnotation`: Java 14+, non-enum Serializable class, `private static final long serialVersionUID`.
    if missing_serial
        && level.is_some_and(|v| v >= 14)
        && has_private
        && has_static
        && has_final
        && parent_kind != Some("enum")
        && !has_annotation_named(node, text, "Serial")
        && node
            .child_by_field_name("type")
            .is_some_and(|ty| &text[ty.byte_range()] == "long")
    {
        let mut c = node.walk();
        for decl in node
            .named_children(&mut c)
            .filter(|n| n.kind() == "variable_declarator")
        {
            if let Some(id) = decl.child_by_field_name("name")
                && &text[id.byte_range()] == "serialVersionUID"
                && is_enclosing_serializable(r, file, node)
            {
                warn(
                    report,
                    node,
                    text,
                    id.start_byte(),
                    MISSING_SERIAL,
                    "'serialVersionUID' can be annotated with '@Serial' annotation".to_owned(),
                )?;
            }
        }
    }

    // `FieldMayBeFinal` (`FinalUtils.canBeFinal`): private non-final non-volatile unannotated field
    // that is either (a) initialized at declaration and never written anywhere in the class body, or
    // (b) non-static, uninitialized at declaration, unconditionally assigned exactly once in every
    // non-delegating constructor of the class, and never written outside those constructors.
    if may_be_final
        && has_private
        && !has_final
        && !has_volatile
        && !has_framework_annotation(node, text)
    {
        let Some(body) = node.parent() else {
            return Ok(());
        };
        let mut c = node.walk();
        for decl in node
            .named_children(&mut c)
            .filter(|n| n.kind() == "variable_declarator")
        {
            let Some(id) = decl.child_by_field_name("name") else {
                continue;
            };
            let name = &text[id.byte_range()];
            let can_be_final = if decl.child_by_field_name("value").is_some() {
                !field_written_in_body(body, node.id(), text, name)
            } else if !has_static {
                field_assigned_only_in_all_constructors(body, node.id(), text, name)
            } else {
                false
            };
            if can_be_final {
                warn(
                    report,
                    node,
                    text,
                    id.start_byte(),
                    FIELD_MAY_BE_FINAL,
                    format!("Field '{name}' may be 'final'"),
                )?;
            }
        }
    }
    Ok(())
}

/// Checks IDEA's `FinalUtils.canBeFinal` constructor-assignment case:
/// non-static uninitialized field has at least one constructor, is unconditionally assigned (`=`)
/// once in every non-`this(...)`-delegating constructor, and is never written outside constructors.
fn field_assigned_only_in_all_constructors(
    body: Node<'_>,
    decl_id: usize,
    text: &str,
    name: &str,
) -> bool {
    let mut constructors = Vec::new();
    let mut c = body.walk();
    for ch in body.named_children(&mut c) {
        if ch.id() == decl_id {
            continue;
        }
        if ch.kind() == "constructor_declaration" {
            constructors.push(ch);
        } else if field_written_in_body(ch, decl_id, text, name) {
            return false;
        }
    }
    if constructors.is_empty() {
        return false;
    }
    let mut non_delegating = 0usize;
    for ctor in constructors {
        let Some(ctor_body) = ctor.child_by_field_name("body") else {
            return false;
        };
        if constructor_delegates_to_this(ctor_body, text) {
            // A delegating constructor (`this(...)`) cannot also write a final field.
            if field_written_in_body(ctor_body, decl_id, text, name) {
                return false;
            }
            continue;
        }
        non_delegating += 1;
        let mut top_level_assigns = 0usize;
        let mut bc = ctor_body.walk();
        for stmt in ctor_body.named_children(&mut bc) {
            if matches!(
                stmt.kind(),
                "line_comment" | "block_comment" | "explicit_constructor_invocation"
            ) {
                continue;
            }
            if stmt.kind() == "expression_statement"
                && let Some(expr) = stmt.named_child(0)
                && expr.kind() == "assignment_expression"
                && expr
                    .child_by_field_name("operator")
                    .is_some_and(|op| op.kind() == "=")
                && expr
                    .child_by_field_name("left")
                    .is_some_and(|lhs| is_field_lhs(lhs, text, name))
            {
                if expr
                    .child_by_field_name("right")
                    .is_some_and(|rhs| field_written_in_body(rhs, decl_id, text, name))
                {
                    return false;
                }
                top_level_assigns += 1;
            } else if field_written_in_body(stmt, decl_id, text, name) {
                // Written inside a branch/loop/nested expression -> not definitely assigned once.
                return false;
            }
        }
        if top_level_assigns != 1 {
            return false;
        }
    }
    non_delegating > 0
}

fn constructor_delegates_to_this(ctor_body: Node<'_>, text: &str) -> bool {
    let mut c = ctor_body.walk();
    for ch in ctor_body.named_children(&mut c) {
        if ch.kind() == "explicit_constructor_invocation" {
            return text[ch.byte_range()].trim_start().starts_with("this");
        }
    }
    false
}

fn is_field_lhs(lhs: Node<'_>, text: &str, name: &str) -> bool {
    match lhs.kind() {
        "identifier" => &text[lhs.byte_range()] == name,
        "field_access" => {
            lhs.child_by_field_name("object")
                .is_some_and(|o| o.kind() == "this")
                && lhs
                    .child_by_field_name("field")
                    .is_some_and(|f| &text[f.byte_range()] == name)
        }
        _ => false,
    }
}

fn is_enclosing_serializable(r: &Resolver<'_>, file: u32, field_node: Node<'_>) -> bool {
    let Some(owner_node) = field_node.parent().and_then(|b| b.parent()) else {
        return false;
    };
    let Some(name_node) = owner_node.child_by_field_name("name") else {
        return false;
    };
    let Ok(def) = r.db.target(file, name_node.start_byte() as u32) else {
        return false;
    };
    let fqn = r.db.fqn(def.symbol);
    r.assignable_types(&fqn).iter().any(|ty| {
        matches!(
            ty.as_str(),
            "java.io.Serializable"
                | "Serializable"
                | "java.lang.Throwable"
                | "Throwable"
                | "java.lang.Exception"
                | "Exception"
                | "java.lang.RuntimeException"
                | "RuntimeException"
                | "java.util.EventObject"
        )
    })
}

fn field_written_in_body(body: Node<'_>, decl_id: usize, text: &str, name: &str) -> bool {
    let mut stack = vec![body];
    let mut visited = 0usize;
    while let Some(node) = stack.pop() {
        visited += 1;
        if visited > 16_384 {
            // Conservative on huge classes: assume written rather than false positive.
            return true;
        }
        if node.id() == decl_id {
            continue;
        }
        match node.kind() {
            "assignment_expression" => {
                if let Some(lhs) = node.child_by_field_name("left")
                    && target_matches_field(lhs, text, name)
                {
                    return true;
                }
            }
            "update_expression" => {
                let mut c = node.walk();
                if node
                    .named_children(&mut c)
                    .any(|ch| target_matches_field(ch, text, name))
                {
                    return true;
                }
            }
            _ => {}
        }
        let mut c = node.walk();
        for ch in node.named_children(&mut c) {
            stack.push(ch);
        }
    }
    false
}

fn target_matches_field(mut lhs: Node<'_>, text: &str, name: &str) -> bool {
    while lhs.kind() == "parenthesized_expression" {
        let Some(inner) = lhs.named_child(0) else {
            break;
        };
        lhs = inner;
    }
    match lhs.kind() {
        "identifier" => &text[lhs.byte_range()] == name,
        "field_access" => lhs
            .child_by_field_name("field")
            .is_some_and(|f| &text[f.byte_range()] == name),
        _ => false,
    }
}
