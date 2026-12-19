//! Inspect the declared component type and the references to the actual
//! spread parameter. The annotation inspection has a different anchor.
use super::{
    members::{declaration, safe_varargs},
    warn,
};
use crate::{Collector, flow::children};
use anyhow::Result;
use rivo_java::{Definition, RefId, Resolver, SymbolId};
use rivo_syntax::Kind;
use tree_sitter::Node;

const DETECTOR: &str = "SafeVarargsDetector";
const REIFIABLE: &str = "SafeVarargsOnNonReifiableType";
pub(in crate::style) const RULES: [&str; 2] = [DETECTOR, REIFIABLE];

pub(in crate::style) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    spread: Node<'_>,
    text: &str,
    level: Option<u16>,
) -> Result<()> {
    if level.is_some_and(|v| v < 7) {
        return Ok(());
    }
    let Some(params) = spread.parent().filter(|n| n.kind() == "formal_parameters") else {
        return Ok(());
    };
    let Some(decl) = params.parent().filter(|n| {
        matches!(
            n.kind(),
            "method_declaration" | "constructor_declaration" | "record_declaration"
        )
    }) else {
        return Ok(());
    };
    let Some(id) = declaration(r, file, decl) else {
        return Ok(());
    };
    let sym = r.db.symbol(id);
    let Some(last) = sym
        .params
        .last()
        .filter(|p| spread.byte_range().contains(&(p.at.start as usize)))
    else {
        return Ok(());
    };
    let Some(element) = children(spread).find(|ch| {
        !matches!(
            ch.kind(),
            "modifiers" | "annotation" | "marker_annotation" | "variable_declarator"
        )
    }) else {
        return Ok(());
    };
    let mut anchor = decl;
    if sym.kind == Kind::Record
        && let Some(body) = decl.child_by_field_name("body")
    {
        // A physical canonical constructor has its own PSI parameters.
        // Compact constructors borrow the record header's components.
        for member in children(body) {
            match member.kind() {
                "compact_constructor_declaration" => {
                    anchor = member;
                    break;
                }
                "constructor_declaration" => {
                    if let Some(ctor) = declaration(r, file, member)
                        && r.erased_parameters(ctor) == r.erased_parameters(id)
                    {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
    }
    let annotated = safe_varargs(r, file, anchor, text);
    let concrete = reifiable(r, id, element, text);
    if annotated {
        let eligible = sym.kind == Kind::Constructor
            || sym.has_flag("final")
            || sym.has_flag("static")
            || (sym.has_flag("private") && level.is_none_or(|l| l >= 9));
        if concrete && eligible && sym.kind != Kind::Record {
            warn(
                report,
                decl,
                text,
                element.start_byte(),
                REIFIABLE,
                "@SafeVarargs is not applicable to reifiable types".into(),
            )?;
        }
    } else if !concrete && let Some(name) = anchor.child_by_field_name("name") {
        let param = Definition {
            symbol: id,
            parameter: Some((sym.params.len() - 1) as u32),
        };
        if anchor.kind() != "record_declaration"
            && let Some(body) = anchor.child_by_field_name("body")
            && assigned(report, r, body, param, &last.name)?
        {
            return Ok(());
        }
        warn(
            report,
            anchor,
            text,
            name.start_byte(),
            DETECTOR,
            "Possible heap pollution from parameterized vararg type".into(),
        )?;
    }
    Ok(())
}

// PsiUtil.isAccessedForReading skips parentheses around a reference. An
// array access on the left still reads the reference to the array itself.
fn assigned(
    report: &Collector<'_>,
    r: &mut Resolver<'_>,
    body: Node<'_>,
    param: Definition,
    name: &str,
) -> Result<bool> {
    let file = param.symbol.file;
    let refs = &r.db.unit(file).refs;
    let start = refs.partition_point(|v| (v.at.start as usize) < body.start_byte());
    for (i, reference) in refs.iter().enumerate().skip(start) {
        if reference.at.start as usize >= body.end_byte() {
            break;
        }
        if i.is_multiple_of(128) {
            report.budget.check()?;
        }
        if reference.name.as_str() != name {
            continue;
        }
        let Some(mut expr) =
            body.descendant_for_byte_range(reference.at.start as usize, reference.at.end as usize)
        else {
            continue;
        };
        while let Some(parent) = expr
            .parent()
            .filter(|n| n.kind() == "parenthesized_expression")
        {
            expr = parent;
        }
        if let Some(parent) = expr
            .parent()
            .filter(|n| n.kind() == "assignment_expression")
            && parent.child_by_field_name("left") == Some(expr)
            && parent
                .child_by_field_name("operator")
                .is_some_and(|op| op.kind() == "=")
            && r.definition(RefId {
                file,
                local: i as u32,
            }) == Some(param)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn reifiable(r: &Resolver<'_>, id: SymbolId, mut element: Node<'_>, text: &str) -> bool {
    loop {
        match element.kind() {
            "array_type" => {
                let Some(inner) = element.child_by_field_name("element") else {
                    return true;
                };
                element = inner;
            }
            "annotated_type" => {
                let Some(inner) = children(element).last() else {
                    return true;
                };
                element = inner;
            }
            "generic_type" => {
                // Even '? extends Object' has an explicit bound.
                return children(element)
                    .find(|n| n.kind() == "type_arguments")
                    .is_some_and(|args| {
                        children(args).all(|arg| {
                            arg.kind() == "wildcard"
                                && children(arg)
                                    .all(|n| matches!(n.kind(), "annotation" | "marker_annotation"))
                        })
                    });
            }
            "scoped_type_identifier" => {
                // Raw and unbounded outer types are reifiable. A parameterized
                // non-static owner carries its arguments into the member.
                let Some(outer) = children(element).next() else {
                    return true;
                };
                if outer.kind() == "type_identifier" {
                    return true;
                }
                element = outer;
            }
            "type_identifier" => return simple_reifiable(r, id, &text[element.byte_range()]),
            _ => return true,
        }
    }
}

fn simple_reifiable(r: &Resolver<'_>, id: SymbolId, name: &str) -> bool {
    let mut current = Some(id);
    while let Some(scope) = current {
        let owner = r.db.symbol(scope);
        if owner.type_params.iter().any(|v| v == name) {
            return false;
        }
        if owner.has_flag("static") {
            break;
        }
        current = owner
            .owner
            .filter(|&i| i < scope.local)
            .map(|local| SymbolId { local, ..scope });
    }
    // An unqualified, non-static member in its own generic outer class
    // has an implicit parameterized qualifier (Outer<T>.Inner).
    let fqn = r.type_name(id, name);
    let [member] = r.db.types_named(&fqn) else {
        return true;
    };
    let mut part = *member;
    while let Some(outer) = r.db.owner_type(part) {
        let ty = r.db.symbol(part);
        if ty.has_flag("static") || ty.kind != Kind::Class || !ty.type_params.is_empty() {
            break;
        }
        if !r.db.symbol(outer).type_params.is_empty() {
            return false;
        }
        part = outer;
    }
    true
}
