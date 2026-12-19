//! Resolve the invoked overload before using its annotations. Unrelated
//! annotations with the same simple name must not affect local flow.
use super::{Flow, Node, Summary, Value, parse};
use rivo_java::{Resolver, annotations};
use rivo_syntax::{Annotation, Kind, Span, Unit};

fn name<'a>(unit: &'a Unit, annotation: &'a Annotation) -> &'a str {
    annotations::imported(unit, &annotation.name)
}

fn annotation_value(unit: &Unit, attrs: &[Annotation]) -> Value {
    use crate::nullability::{Nullability, declared};
    match attrs.iter().find_map(|a| declared(unit, a)) {
        Some(Nullability::Nullable) => Value::Nullable,
        Some(Nullability::NonNull) => Value::NonNull,
        None => Value::Unknown,
    }
}

/// JSpecify targets TYPE_USE. A prefix on an array therefore applies
/// to the leaf type. Legacy declaration annotations keep their meaning.
pub(super) fn declared(unit: &Unit, at: Span, attrs: &[Annotation], enhanced: bool) -> (Value, u8) {
    let Some(shape) = unit.type_annotations(at) else {
        return (annotation_value(unit, attrs), 0);
    };
    let mut result = Value::Unknown;
    let mut elements = 0u8;
    let mut apply = |depth: u16, attr: &Annotation| {
        let value = annotation_value(unit, std::slice::from_ref(attr));
        if depth == 0 && value != Value::Unknown {
            result = value;
        } else if enhanced && value == Value::Nullable && (1..=8).contains(&depth) {
            elements |= 1 << (depth - 1);
        }
    };
    for attr in attrs {
        let depth = if name(unit, attr).starts_with("org.jspecify.annotations.") {
            shape.dimensions
        } else {
            0
        };
        apply(depth, attr);
    }
    for (depth, attr) in &shape.explicit {
        if enhanced || *depth >= shape.postfix {
            apply(*depth, attr);
        }
    }
    (result, elements)
}

impl Flow<'_> {
    pub(super) fn binding(&self, n: Node<'_>) -> Option<Summary> {
        let checks = self.checks.as_ref()?;
        let db = checks.db;
        let name_node = n.child_by_field_name("name")?;
        let site = db.reference_at(checks.file, name_node.start_byte() as u32)?;
        let arity = db.reference(site).args.len();
        if arity > super::MAX_PARAMETERS {
            return None;
        }
        if !db.may_have_flow_contract(site) {
            return platform_summary(db, site, arity);
        }
        let Some(target) = Resolver::new(db).definition(site).map(|d| d.symbol) else {
            return platform_summary(db, site, arity);
        };
        let symbol = db.symbol(target);
        if symbol.kind != Kind::Method
            || symbol.params.len() != db.reference(site).args.len()
            || symbol.params.last().is_some_and(|p| p.ty.ends_with("..."))
        {
            return None;
        }
        let unit = db.unit(target.file);
        let rules = symbol
            .annotations
            .iter()
            .find(|attr| {
                matches!(
                    name(unit, attr),
                    "org.jetbrains.annotations.Contract" | "org.springframework.lang.Contract"
                )
            })
            .and_then(|attr| annotations::first(attr, &["value"]))
            .and_then(|s| parse::parse(&s, symbol.params.len()))
            .unwrap_or_default();
        let (mut result, elements) =
            declared(unit, symbol.at, &symbol.annotations, checks.enhanced);
        if result == Value::Unknown && unit.is_inferred_nullable(target.local) {
            result = Value::Nullable;
        }
        let required = symbol
            .params
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                (declared(unit, p.at, unit.parameter_annotations(p), checks.enhanced).0
                    == Value::NonNull)
                    .then_some(i)
            })
            .collect::<Vec<_>>();
        if rules.is_empty() && result == Value::Unknown && elements == 0 && required.is_empty() {
            return None;
        }
        let read = if result == Value::Nullable && symbol.params.is_empty() {
            self.repeatable_read(n, target)
        } else {
            None
        };
        Some(Summary {
            read,
            rules,
            result,
            elements,
            required,
            arity: symbol.params.len(),
        })
    }
}

/// Bundled JDK external `@NotNull` parameter annotations matching IDEA's
/// `jdkAnnotations` (`java/util/annotations.xml`, etc.) for common standard
/// library methods whose first argument is unconditionally dereferenced.
fn platform_summary(
    db: &rivo_java::Snapshot,
    site: rivo_java::RefId,
    arity: usize,
) -> Option<Summary> {
    let r = db.reference(site);
    let required: &[usize] = match (r.name.as_str(), arity) {
        ("copyOf" | "copyOfRange" | "fill" | "binarySearch" | "stream" | "spliterator", 1..=4) => {
            &[0]
        }
        _ => return None,
    };
    let mut resolver = Resolver::new(db);
    let recv = resolver.receiver_type(site)?;
    let raw = recv.split('<').next().unwrap_or(&recv);
    let matched = matches!(raw, "java.util.Arrays" | "Arrays")
        && matches!(
            r.name.as_str(),
            "copyOf" | "copyOfRange" | "fill" | "binarySearch" | "stream" | "spliterator"
        );
    if !matched {
        return None;
    }
    Some(Summary {
        read: None,
        rules: Vec::new(),
        result: Value::Unknown,
        elements: 0,
        required: required.to_vec(),
        arity,
    })
}

pub(super) fn nonnull_label<'a>(
    unit: &'a Unit,
    method: &'a rivo_syntax::Symbol,
) -> Option<&'a str> {
    let (value, _) = declared(unit, method.at, &method.annotations, true);
    if value != Value::NonNull {
        return None;
    }
    let outer = unit
        .type_annotations(method.at)
        .into_iter()
        .flat_map(|s| s.explicit.iter())
        .filter_map(|(depth, a)| (*depth == 0).then_some(a));
    outer
        .chain(method.annotations.iter())
        .find(|a| annotation_value(unit, std::slice::from_ref(*a)) == Value::NonNull)
        .map(|a| annotations::short(&a.name))
}
