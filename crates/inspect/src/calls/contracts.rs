//! Explicit result contracts and intentional parse validation.
use crate::{declarations::declaration, flow::children};
use rivo_java::{RefId, Resolver, Snapshot, SymbolId, annotations};
use rivo_syntax::{Annotation, Kind, SimpleBody, Unit};
use tree_sitter::Node;

fn policy(unit: &Unit, attributes: &[Annotation]) -> Option<bool> {
    let mut check = None;
    for attr in attributes {
        match annotations::imported(unit, &attr.name) {
            "com.google.errorprone.annotations.CanIgnoreReturnValue" => return Some(false),
            "javax.annotation.CheckReturnValue"
            | "org.assertj.core.annotation.CheckReturnValue"
            | "com.google.errorprone.annotations.CheckReturnValue"
            | "org.jetbrains.annotations.CheckReturnValue" => check = Some(true),
            "org.jetbrains.annotations.Contract"
                if annotations::arguments(attr).any(|pair| pair == ("pure", "true")) =>
            {
                check = Some(true)
            }
            _ => {}
        }
    }
    check
}

// The IDEA source profile applies a default result contract to this API
// namespace. Its binary distributions carry their own method annotations.
fn assertion_api(package: &str) -> bool {
    package == "org.assertj.core.api" || package.starts_with("org.assertj.core.api.")
}

/// A negative answer is conclusive. For common overloaded names, avoid
/// scanning a project-wide index and let the resolver narrow the candidates.
pub(super) fn possible(db: &Snapshot, site: RefId) -> bool {
    let r = db.reference(site);
    let candidates = db.named(&r.name);
    candidates.len() > 32
        || candidates.iter().any(|&id| {
            let s = db.symbol(id);
            s.kind == Kind::Method
                && !matches!(s.ty.as_str(), "" | "void")
                && (id.file == site.file && r.args.is_empty() && s.params.is_empty()
                    || (s.params.len() == r.args.len()
                        && matches!(
                            db.unit(id.file).simple_body(id.local),
                            Some(
                                SimpleBody::ReturnsMember(_)
                                    | SimpleBody::ReturnsLiteral
                                    | SimpleBody::Computes { .. }
                            )
                        ))
                    || assertion_api(&db.unit(id.file).package)
                    || !s.annotations.is_empty()
                    || s.owner.is_some_and(|owner| {
                        !db.unit(id.file).symbols[owner as usize]
                            .annotations
                            .is_empty()
                    }))
        })
}

pub(super) fn declared(
    resolver: &mut Resolver<'_>,
    file: u32,
    method: SymbolId,
    root: Node<'_>,
    call: Node<'_>,
    enhanced: bool,
) -> Option<String> {
    let db = resolver.db;
    let m = db.symbol(method);
    if m.kind != Kind::Method || matches!(m.ty.as_str(), "" | "void") {
        return None;
    }
    let unit = db.unit(method.file);
    let owner = db.symbol(db.owner_type(method)?);
    policy(unit, &m.annotations)
        .or_else(|| policy(unit, &owner.annotations))
        .unwrap_or_else(|| {
            if !enhanced
                && assertion_api(&unit.package)
                && !db.path(method.file).contains("!/")
                && m.name != "assertThat"
            {
                return true;
            }
            if m.has_flag("synchronized") {
                return false;
            }
            let fixed = owner.has_flag("final")
                || m.has_flag("final")
                || m.has_flag("static")
                || m.has_flag("private");
            let created = call.child_by_field_name("object").is_some_and(|n| {
                n.kind() == "object_creation_expression"
                    && !children(n).any(|c| c.kind() == "class_body")
            });
            super::reads::read_result(resolver, method, fixed)
                || ((fixed || created)
                    && file == method.file
                    && m.params.is_empty()
                    && accessor(resolver, method, root) == Some(true))
        })
        .then(|| owner.name.clone())
}

/// Inspect a statically known implementation in this syntax tree only.
/// No calls, volatile reads, increments or other statements are allowed.
fn accessor(resolver: &mut Resolver<'_>, method: SymbolId, root: Node<'_>) -> Option<bool> {
    let db = resolver.db;
    let body = declaration(root, db.symbol(method))?.child_by_field_name("body")?;
    let mut statements = children(body);
    let ret = statements.next()?;
    if ret.kind() != "return_statement" || statements.next().is_some() {
        return None;
    }
    let value = children(ret).next()?;
    let field = match value.kind() {
        "identifier" => value,
        "field_access" => {
            let receiver = value.child_by_field_name("object")?;
            if !matches!(receiver.kind(), "this" | "identifier") {
                return None;
            }
            value.child_by_field_name("field")?
        }
        _ => return None,
    };
    let at = db.reference_at(method.file, field.start_byte() as u32)?;
    if let Some(def) = resolver.definition(at) {
        let s = db.symbol(def.symbol);
        return Some(s.kind == Kind::Field && !s.has_flag("volatile"));
    }
    // Array length is final and non-volatile. Resolve the receiver in
    // the caller's actual scope, including effectively final captures.
    Some(
        db.reference(at).name == "length"
            && resolver
                .receiver_type(at)
                .is_some_and(|ty| ty.ends_with("[]")),
    )
}

/// A parser in a guarded conversion can be used solely to check the input.
/// Only a handler on the active try body can observe a thrown exception.
pub(super) fn used_for_validation(mut node: Node<'_>, text: &str) -> bool {
    for _ in 0..80 {
        let Some(parent) = node.parent() else {
            return false;
        };
        match parent.kind() {
            "method_declaration"
            | "constructor_declaration"
            | "class_body"
            | "lambda_expression" => break,
            "try_statement" | "try_with_resources_statement"
                if parent.child_by_field_name("body") == Some(node) =>
            {
                for clause in children(parent).filter(|n| n.kind() == "catch_clause") {
                    let ty = children(clause)
                        .find(|n| n.kind() == "catch_formal_parameter")
                        .and_then(|param| children(param).find(|n| n.kind() == "catch_type"));
                    if ty.is_some_and(|n| {
                        text[n.byte_range()].split('|').any(|t| {
                            matches!(
                                t.trim().trim_start_matches("java.lang."),
                                "NumberFormatException"
                                    | "IllegalArgumentException"
                                    | "RuntimeException"
                                    | "Exception"
                                    | "Throwable"
                            )
                        })
                    }) {
                        return true;
                    }
                }
            }
            _ => {}
        }
        node = parent;
    }
    false
}
