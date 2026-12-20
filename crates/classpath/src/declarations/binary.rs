//! Turn actual field and method descriptors into a read-only declaration unit.
//! No class loading, bytecode execution, javap or source generation.
use super::View;
use crate::classfile;
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::CallPattern;
use rivo_syntax::{DeclarationRange, Kind, Parameter, Span, Symbol, Unit};

fn symbol(name: &str, kind: Kind, flags: usize) -> Symbol {
    let flags = [
        (1, "public"),
        (2, "private"),
        (4, "protected"),
        (8, "static"),
        (16, "final"),
        (0x400, "abstract"),
    ]
    .into_iter()
    .filter(|(bit, _)| flags & bit != 0)
    .map(|(_, name)| name.to_owned())
    .collect();
    Symbol {
        name: name.into(),
        kind,
        flags,
        at: Span::default(),
        extent: 0..0,
        declaration: DeclarationRange {
            start_line: 0,
            end_line: 0,
            start_column: 0,
            end_column: 0,
        },
        owner: None,
        ty: String::new(),
        params: vec![],
        parents: vec![],
        type_params: vec![],
        annotations: vec![],
        doc_deprecated: false,
        value: Default::default(),
    }
}

use rivo_java_se::{descriptor::decode, generics};

pub(crate) struct BinaryMember {
    pub symbol: Symbol,
    pub bounds: Vec<(String, String)>,
    pub throws: Vec<String>,
}

fn type_parameters(symbol: &mut Symbol, vars: Vec<generics::Parameter>) -> Vec<(String, String)> {
    let mut bounds = Vec::new();
    for p in vars {
        for ty in p.bounds {
            bounds.push((p.name.clone(), ty.to_string()));
        }
        symbol.type_params.push(p.name);
    }
    bounds
}

pub(crate) fn member(item: &classfile::Member<'_>, owner: &str) -> Option<BinaryMember> {
    member_with_descriptor(item, owner, item.descriptor)
}

fn member_with_descriptor(
    item: &classfile::Member<'_>,
    owner: &str,
    descriptor: &str,
) -> Option<BinaryMember> {
    let (name, kind) = if item.name == "<init>" {
        (owner, Kind::Constructor)
    } else if descriptor.starts_with('(') {
        (item.name, Kind::Method)
    } else {
        (item.name, Kind::Field)
    };
    let mut sym = symbol(name, kind, item.flags);
    let mut bounds = Vec::new();
    let mut throws: Vec<_> = item
        .exceptions
        .iter()
        .map(|s| s.replace(['/', '$'], "."))
        .collect();
    sym.owner = Some(0);
    if let Some(mut parameters) = rivo_java_se::descriptor::parameters(descriptor) {
        while !parameters.is_empty() {
            if sym.params.len() >= 255 {
                return None;
            }
            let mut ty = decode(rivo_java_se::descriptor::take_type(&mut parameters)?)?;
            if item.varargs
                && parameters.is_empty()
                && let Some(stem) = ty.strip_suffix("[]")
            {
                ty = format!("{stem}...");
            }
            sym.params.push(Parameter {
                name: format!("arg{}", sym.params.len()),
                ty,
                at: Span::default(),
            });
        }
        if kind != Kind::Constructor {
            sym.ty = decode(descriptor.split_once(')')?.1)?;
        }
        // Constructors can include hidden outer-instance parameters in the
        // descriptor. Only use a signature with matching parameter slots.
        if let Some(generic) = item.signature.and_then(generics::parse_method)
            && generic.inputs.len() == sym.params.len()
        {
            bounds = type_parameters(&mut sym, generic.parameters);
            // The Exceptions table is erased. javac emits ThrowsSignature
            // only when generic information would otherwise be lost.
            if !generic.throws.is_empty() && generic.throws.len() == throws.len() {
                throws = generic.throws.iter().map(ToString::to_string).collect();
            }
            for (p, t) in sym.params.iter_mut().zip(&generic.inputs) {
                p.ty = t.to_string();
            }
            if item.varargs
                && let Some(p) = sym.params.last_mut()
                && let Some(element) = p.ty.strip_suffix("[]")
            {
                p.ty = format!("{element}...");
            }
            if kind != Kind::Constructor {
                sym.ty = generic.output.to_string();
            }
        }
    } else {
        sym.ty = item
            .signature
            .and_then(generics::parse_field)
            .map(|t| t.to_string())
            .or_else(|| decode(descriptor))?;
    }
    Some(BinaryMember {
        symbol: sym,
        bounds,
        throws,
    })
}

pub(super) fn unit(fqn: &str, bytes: &[u8], view: View, budget: &Budget) -> Result<Unit> {
    parse_unit(fqn, bytes, budget, view, None)
}

/// Private methods and generated enum constructors can be navigation
/// targets. They remain outside the binding and completion view.
pub(crate) fn call_unit(fqn: &str, bytes: &[u8], budget: &Budget) -> Result<Unit> {
    parse_unit(fqn, bytes, budget, View::CallTarget, None)
}

/// Only signatures competing for a slot enter the temporary name index.
pub(crate) fn call_index(
    fqn: &str,
    bytes: &[u8],
    budget: &Budget,
    pattern: &CallPattern<'_>,
) -> Result<Unit> {
    parse_unit(fqn, bytes, budget, View::CallTarget, Some(pattern))
}

fn parse_unit(
    fqn: &str,
    bytes: &[u8],
    budget: &Budget,
    view: View,
    pattern: Option<&CallPattern<'_>>,
) -> Result<Unit> {
    let (header, fields, details) = classfile::view::parse(bytes)?;
    ensure!(
        header.name.replace(['/', '$'], ".") == fqn,
        "Class and archive entry disagree"
    );
    let call_scope = view != View::Binding;
    let source = if call_scope {
        header.source_class()
    } else {
        None
    };
    let (package, name) = fqn.rsplit_once('.').unwrap_or(("", fqn));
    let kind = if header.flags & 0x2000 != 0 {
        Kind::Annotation
    } else if header.flags & 0x0200 != 0 {
        Kind::Interface
    } else {
        Kind::Class
    };
    let flags = if view == View::Documentation {
        details.inner_flags.unwrap_or(header.flags)
    } else {
        header.flags
    };
    let mut ty = symbol(name, kind, flags);
    // The canonical FQN alone cannot distinguish a containing type from
    // a package. Preserve the InnerClasses/EnclosingMethod relationship.
    if view == View::Binding && details.enclosing.is_some() {
        ty.flags.push("binary_nested".into());
    }
    let superclass = header.parents.first().copied();
    ty.parents = header
        .parents
        .into_iter()
        .map(|p| p.replace(['/', '$'], "."))
        .collect();
    let mut bounds = Vec::new();
    if let Some(signature) = header.signature.and_then(generics::parse_class) {
        bounds = type_parameters(&mut ty, signature.parameters);
        ty.parents = signature.parents.iter().map(ToString::to_string).collect();
    }
    // JVMS 4.1 mandates Object in an interface's super_class slot.
    // It is not a Java superinterface or part of its SAM descriptor.
    if matches!(kind, Kind::Interface | Kind::Annotation) {
        ty.parents.retain(|parent| parent != "java.lang.Object");
    }
    let mut unit = Unit::from_classfile(package.into(), bytes, vec![ty]);
    unit.record_classfile_bounds(0, bounds);
    let mut expanded = header.signature.map_or(0, str::len);
    if call_scope && pattern.is_none() && !details.inner.is_empty() {
        let mut inner = Vec::with_capacity(details.inner.len());
        for (name, _) in &details.inner {
            expanded += name.len();
            ensure!(expanded <= 1_048_576, "Class nesting table is too large");
            inner.push(name.replace(['/', '$'], "."));
        }
        unit.binary_inners = inner.into_boxed_slice();
    }
    details.apply_annotations(None, &mut unit, 0, &mut expanded)?;
    for (n, (item, info)) in fields.into_iter().zip(&details.members).enumerate() {
        if n % 64 == 0 {
            budget.check()?;
        }
        if let Some(pattern) = pattern
            && (item.name.starts_with('<') || pattern.rank_member(item.name).is_none())
        {
            continue;
        }
        if item.flags & 2 != 0 {
            unit.hidden_instance_members |= item.flags & 8 == 0 && item.name != "<init>";
            if view != View::Documentation
                && (view != View::CallTarget
                    || (pattern.is_none() && !item.descriptor.starts_with('(')))
            {
                continue;
            }
        }
        expanded += item.name.len() + item.descriptor.len() + item.signature.map_or(0, str::len);
        expanded += item.exceptions.iter().map(|x| x.len()).sum::<usize>();
        ensure!(
            unit.symbols.len() < 8192 && expanded <= 1_048_576,
            "Class signature table is too large"
        );
        let (visible, hidden) = item.visible_descriptor(
            call_scope && header.flags & 0x4000 != 0,
            call_scope && details.enclosing_instance,
        )?;
        if let Some(BinaryMember {
            symbol: mut s,
            bounds,
            throws,
        }) = member_with_descriptor(&item, name, &visible)
        {
            // Retain the type of an evaluable compiled initializer. A
            // source reference to the constant reads its value separately.
            if view == View::Documentation
                && s.kind == Kind::Field
                && let Some(index) = info.constant
                && details.non_finite(index, item.descriptor).is_none()
            {
                s.value = rivo_syntax::Expr::Typed(s.ty.as_str().into());
            }
            let mut inferred = Vec::new();
            classfile::names::assign_visible(&mut s, info, hidden, |index| {
                if call_scope {
                    inferred.push(index);
                }
            });
            if kind == Kind::Interface
                && s.kind == Kind::Method
                && !s.has_flag("static")
                && !s.has_flag("abstract")
            {
                s.flags.push("default".to_owned());
            }
            let local = unit.symbols.len() as u32;
            if call_scope && s.kind.callable() {
                unit.binary_methods.push(rivo_syntax::BinaryMethod {
                    local,
                    descriptor: visible.into_owned().into_boxed_str(),
                    inferred: inferred.into_boxed_slice(),
                    source: None,
                });
            }
            if s.kind == Kind::Constructor {
                let delegate = info
                    .code
                    .and_then(|code| details.delegate(code, header.name, superclass));
                if let Some((_, descriptor)) = delegate {
                    expanded += descriptor.len();
                    ensure!(
                        expanded <= 1_048_576,
                        "Constructor signatures are too large"
                    );
                }
                unit.record_binary_constructor(local, item.descriptor, delegate);
            }
            unit.symbols.push(s);
            unit.record_classfile_bounds(local, bounds);
            details.apply_annotations(Some(n), &mut unit, local, &mut expanded)?;
            unit.record_exceptions(local, throws);
        }
    }
    unit.binary_source = source.map(String::into_boxed_str);
    unit.binary_version = Some(header.version);
    Ok(unit)
}
