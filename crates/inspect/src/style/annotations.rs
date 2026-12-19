//! Mirrors IDEA's `DefaultAnnotationParamInspection`: flags annotation parameter
//! assignments whose value equals the `@interface` element's declared default.
use super::warn;
use crate::Collector;
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_java::Resolver;
use rivo_syntax::{Kind, Lang, syntax_tree};
use std::collections::HashMap;
use tree_sitter::Node;

pub(super) const RULE: &str = "DefaultAnnotationParam";

pub(super) type DefaultsCache = HashMap<String, Vec<(String, String)>>;

pub(super) fn check(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    classpath: &CheckClasspath,
    cache: &mut DefaultsCache,
    file: u32,
    node: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(name_node) = node.child_by_field_name("name") else {
        return Ok(());
    };
    let Some(args) = node.child_by_field_name("arguments") else {
        return Ok(());
    };
    let raw_name = text[name_node.byte_range()].trim();
    if raw_name.is_empty() {
        return Ok(());
    }
    let unit = r.db.unit(file);
    let fqn = resolve_annotation_fqn(r, unit, raw_name);
    let defaults = lookup_defaults(r, classpath, report, cache, &fqn)?;
    if defaults.is_empty() {
        return Ok(());
    }
    let mut cursor = args.walk();
    for child in args.named_children(&mut cursor) {
        if child.kind() == "element_value_pair" {
            let (Some(key_node), Some(val_node)) = (
                child.child_by_field_name("key"),
                child.child_by_field_name("value"),
            ) else {
                continue;
            };
            let key = text[key_node.byte_range()].trim();
            if let Some((_, def)) = defaults.iter().find(|(k, _)| k == key) {
                let val_txt = text[val_node.byte_range()].trim();
                if annotation_values_equal(val_txt, def) {
                    warn(
                        report,
                        node,
                        text,
                        val_node.start_byte(),
                        RULE,
                        "Redundant default parameter value assignment".to_owned(),
                    )?;
                }
            }
        } else if !matches!(child.kind(), "line_comment" | "block_comment") {
            // Single shorthand `@Anno(val)` maps to `value`.
            if let Some((_, def)) = defaults.iter().find(|(k, _)| k == "value") {
                let val_txt = text[child.byte_range()].trim();
                if annotation_values_equal(val_txt, def) {
                    warn(
                        report,
                        node,
                        text,
                        child.start_byte(),
                        RULE,
                        "Redundant default parameter value assignment".to_owned(),
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn resolve_annotation_fqn(r: &Resolver<'_>, unit: &rivo_syntax::Unit, raw_name: &str) -> String {
    let imported = rivo_java::annotations::imported(unit, raw_name);
    if imported.contains('.') {
        return imported.to_owned();
    }
    if !unit.package.is_empty() {
        let same_pkg = format!("{}.{}", unit.package, raw_name);
        if !r.db.types_named(&same_pkg).is_empty() {
            return same_pkg;
        }
    }
    for imp in &unit.imports {
        if !imp.is_static
            && let Some(pkg) = imp.path.strip_suffix(".*")
        {
            let cand = format!("{pkg}.{raw_name}");
            if !r.db.types_named(&cand).is_empty() {
                return cand;
            }
        }
    }
    if let Some(&sym) = r.db.types_named(raw_name).first() {
        return r.db.fqn(sym);
    }
    imported.to_owned()
}

fn lookup_defaults<'a>(
    r: &Resolver<'_>,
    classpath: &CheckClasspath,
    report: &Collector<'_>,
    cache: &'a mut DefaultsCache,
    fqn: &str,
) -> Result<&'a [(String, String)]> {
    if !cache.contains_key(fqn) {
        let mut defaults = Vec::new();
        // Check project source `@interface` first.
        if let Some(&sym_id) = r.db.types_named(fqn).first()
            && r.db.symbol(sym_id).kind == Kind::Annotation
            && !r.db.path(sym_id.file).ends_with(".class")
            && let Ok(src) = r.db.files[sym_id.file as usize].checked_text(report.project)
            && let Ok(tree) = syntax_tree(Lang::Java, &src, report.budget)
        {
            collect_source_defaults(tree.root_node(), &src, &mut defaults);
        }
        if defaults.is_empty() {
            defaults = classpath.annotation_defaults(fqn, report.budget)?;
        }
        cache.insert(fqn.to_owned(), defaults);
    }
    Ok(cache.get(fqn).map_or(&[], Vec::as_slice))
}

fn collect_source_defaults(node: Node<'_>, src: &str, out: &mut Vec<(String, String)>) {
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        if cur.kind() == "annotation_type_element_declaration" {
            if let (Some(name), Some(val)) = (
                cur.child_by_field_name("name"),
                cur.child_by_field_name("value"),
            ) {
                out.push((
                    src[name.byte_range()].trim().to_owned(),
                    src[val.byte_range()].trim().to_owned(),
                ));
            }
            continue;
        }
        let mut cursor = cur.walk();
        for ch in cur.named_children(&mut cursor) {
            stack.push(ch);
        }
    }
}

/// Mirrors IDEA's `AnnotationUtil.equal(PsiAnnotationMemberValue, PsiAnnotationMemberValue)`:
/// recursively compares array initializers and otherwise uses `computeConstantExpression`,
/// which only evaluates JLS 15.28 compile-time constants (primitives and strings) — NEVER
/// enum constants or `.class` literals.
fn annotation_values_equal(supplied: &str, default: &str) -> bool {
    let s = supplied.trim();
    let d = default.trim();
    // Both array initializers: compare element-by-element recursively.
    if s.starts_with('{') && s.ends_with('}') && d.starts_with('{') && d.ends_with('}') {
        let si = s[1..s.len() - 1].trim();
        let di = d[1..d.len() - 1].trim();
        if si.is_empty() && di.is_empty() {
            return true;
        }
        if si.is_empty() || di.is_empty() {
            return false;
        }
        let s_elems: Vec<&str> = si.split(',').map(str::trim).collect();
        let d_elems: Vec<&str> = di.split(',').map(str::trim).collect();
        return s_elems.len() == d_elems.len()
            && s_elems
                .iter()
                .zip(&d_elems)
                .all(|(a, b)| annotation_values_equal(a, b));
    }
    // Boolean constants
    if matches!(s, "true" | "false") && matches!(d, "true" | "false") {
        return s == d;
    }
    // String / char literals
    if (s.starts_with('"') && s.ends_with('"') && d.starts_with('"') && d.ends_with('"'))
        || (s.starts_with('\'') && s.ends_with('\'') && d.starts_with('\'') && d.ends_with('\''))
    {
        return s == d;
    }
    // Integer / long / short / byte constants (including Integer.MAX_VALUE etc.)
    if let (Some(sn), Some(dn)) = (parse_int_const(s), parse_int_const(d)) {
        return sn == dn;
    }
    // Floating-point constants
    if let (Some(sf), Some(df)) = (parse_float_const(s), parse_float_const(d)) {
        return sf == df;
    }
    false
}

fn parse_float_const(s: &str) -> Option<f64> {
    let clean = s.replace('_', "");
    let trimmed = clean.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(&clean);
    if !trimmed.contains(['.', 'e', 'E']) && !s.ends_with(['f', 'F', 'd', 'D']) {
        return None;
    }
    trimmed.parse::<f64>().ok()
}

fn parse_int_const(s: &str) -> Option<i128> {
    match s {
        "Integer.MAX_VALUE" | "java.lang.Integer.MAX_VALUE" => return Some(i32::MAX as i128),
        "Integer.MIN_VALUE" | "java.lang.Integer.MIN_VALUE" => return Some(i32::MIN as i128),
        "Long.MAX_VALUE" | "java.lang.Long.MAX_VALUE" => return Some(i64::MAX as i128),
        "Long.MIN_VALUE" | "java.lang.Long.MIN_VALUE" => return Some(i64::MIN as i128),
        "Short.MAX_VALUE" | "java.lang.Short.MAX_VALUE" => return Some(i16::MAX as i128),
        "Short.MIN_VALUE" | "java.lang.Short.MIN_VALUE" => return Some(i16::MIN as i128),
        "Byte.MAX_VALUE" | "java.lang.Byte.MAX_VALUE" => return Some(i8::MAX as i128),
        "Byte.MIN_VALUE" | "java.lang.Byte.MIN_VALUE" => return Some(i8::MIN as i128),
        _ => {}
    }
    let clean = s.replace('_', "");
    let trimmed = clean.strip_suffix(['L', 'l']).unwrap_or(&clean);
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        i128::from_str_radix(hex, 16).ok()
    } else if let Some(bin) = trimmed
        .strip_prefix("0b")
        .or_else(|| trimmed.strip_prefix("0B"))
    {
        i128::from_str_radix(bin, 2).ok()
    } else {
        trimmed.parse::<i128>().ok()
    }
}
