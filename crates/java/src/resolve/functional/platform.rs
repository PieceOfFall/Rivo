//! A JVM type signature describes a type in terms of variables owned by
//! its declaring class and method. Project those variables along inheritance
//! edges before interpreting a method's inputs or return type.
use super::{Bindings, Shape, Ty};
use crate::resolve::types::implicit_java_name;
use rivo_java_se::generics::{self, Class, Signature, Type, Variance};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

fn size(ty: &Ty) -> usize {
    1 + ty.args.iter().map(size).sum::<usize>() + ty.enclosing.as_deref().map_or(0, size)
}

pub(in crate::resolve) fn expand(template: &Type, map: &Bindings) -> Option<Ty> {
    expand_with::<false>(template, map)
}

pub(in crate::resolve) fn signature_type(template: &Type, map: &Bindings) -> Option<Ty> {
    expand_with::<true>(template, map)
}

fn expand_with<const SIGNATURE: bool>(template: &Type, map: &Bindings) -> Option<Ty> {
    fn visit<const SIGNATURE: bool>(
        ty: &Type,
        bindings: &Bindings,
        remaining: &mut usize,
    ) -> Option<Ty> {
        *remaining = remaining.checked_sub(1)?;
        if ty.variable {
            let Some(value) = bindings.get(&ty.name) else {
                return Some(Ty::default());
            };
            *remaining = remaining.checked_sub(size(value))?;
            let mut projected = value.clone();
            projected.dims += ty.dimensions;
            if SIGNATURE && ty.variance != Variance::Exact {
                projected.variance = ty.variance;
            }
            return (projected.dims <= 255).then_some(projected);
        }
        if ty.variance == Variance::Any {
            if SIGNATURE {
                return Some(Ty {
                    variance: Variance::Extends,
                    ..Ty::named("Object")
                });
            }
            return Some(Ty::default());
        }
        let mut enclosing = None;
        if SIGNATURE {
            for part in &ty.qualifiers {
                if part.arguments.is_empty() && enclosing.is_none() {
                    continue;
                }
                *remaining = remaining.checked_sub(1)?;
                enclosing = Some(Box::new(Ty {
                    name: implicit_java_name(ty.name.get(..part.end)?).to_string(),
                    args: part
                        .arguments
                        .iter()
                        .map(|t| visit::<SIGNATURE>(t, bindings, remaining))
                        .collect::<Option<_>>()?,
                    enclosing,
                    ..Ty::default()
                }));
            }
        }
        Some(Ty {
            name: implicit_java_name(&ty.name).to_owned(),
            dims: ty.dimensions,
            variance: if SIGNATURE {
                ty.variance
            } else {
                Variance::Exact
            },
            enclosing,
            args: ty
                .arguments
                .iter()
                .map(|t| visit::<SIGNATURE>(t, bindings, remaining))
                .collect::<Option<_>>()?,
            ..Ty::default()
        })
    }
    visit::<SIGNATURE>(template, map, &mut 256)
}

pub(in crate::resolve) struct View {
    pub name: String,
    pub decl: Arc<Class>,
    pub args: Bindings,
    pub level: usize,
}

pub(in crate::resolve) fn views(ty: &Ty, release: Option<u16>) -> impl Iterator<Item = View> {
    traverse::<false>(ty, release, false)
}

pub(in crate::resolve) fn member_views(
    ty: &Ty,
    release: Option<u16>,
) -> impl Iterator<Item = View> {
    traverse::<false>(ty, release, true)
}

pub(in crate::resolve) fn signature_views(
    ty: &Ty,
    release: Option<u16>,
    include_object: bool,
) -> impl Iterator<Item = View> {
    traverse::<true>(ty, release, include_object)
}

fn traverse<const SIGNATURE: bool>(
    ty: &Ty,
    release: Option<u16>,
    include_object: bool,
) -> impl Iterator<Item = View> {
    let mut todo = VecDeque::from([(ty.clone(), 0)]);
    let mut visited = HashSet::new();
    std::iter::from_fn(move || {
        while let Some((ty, level)) = todo.pop_front() {
            if visited.len() >= 64 {
                return None;
            }
            if ty.dims != 0
                || (!include_object && ty.name == "Object")
                || !visited.insert(ty.name.clone())
            {
                continue;
            }
            let name = if !ty.name.contains('.') {
                format!("java.lang.{}", ty.name)
            } else {
                ty.name
            };
            let class = if level == 0 {
                generics::class(&name, release)
            } else {
                generics::class_for_inheritance(&name, release)
            };
            let Some(decl) = class else {
                continue;
            };
            let args: Bindings = decl
                .parameters
                .iter()
                .map(|p| p.name.clone())
                .zip(ty.args)
                .collect();
            for parent in &decl.parents {
                if let Some(mut next) = expand_with::<SIGNATURE>(parent, &args) {
                    if SIGNATURE && args.is_empty() && !decl.parameters.is_empty() {
                        next.args.clear();
                        next.enclosing = None;
                    }
                    todo.push_back((next, level + 1));
                }
            }
            return Some(View {
                name,
                decl,
                args,
                level,
            });
        }
        None
    })
}

pub(super) fn descriptor(ty: &Ty, release: Option<u16>) -> Option<Shape> {
    let mut result = None;
    let mut method = None;
    for view in views(ty, release) {
        if !view.decl.interface {
            return None;
        }
        for m in &view.decl.declarations {
            if !m.is_abstract || m.is_static {
                continue;
            }
            let signature = m.signature()?;
            let inputs = signature
                .inputs
                .iter()
                .map(|t| expand(t, &view.args))
                .collect::<Option<Vec<_>>>()?;
            if super::object_method(&m.name, &inputs) {
                continue;
            }
            let next = Shape {
                inputs,
                output: expand(&signature.output, &view.args)?,
            };
            if result.as_ref().is_some_and(|s| *s != next)
                || method.as_ref().is_some_and(|n| *n != m.name)
            {
                return None;
            }
            method = Some(m.name.clone());
            result = Some(next);
        }
    }
    result
}

pub(in crate::resolve) struct Bound {
    class: Arc<Class>,
    index: usize,
    pub args: Bindings,
}

impl PartialEq for Bound {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index
            && Arc::ptr_eq(&self.class, &other.class)
            && self.args == other.args
    }
}

impl Bound {
    pub(in crate::resolve) fn bind(view: &View, index: usize) -> Option<Self> {
        let mut args = view.args.clone();
        for p in &view.decl.declarations.get(index)?.signature()?.parameters {
            args.remove(&p.name);
        }
        Some(Self {
            class: view.decl.clone(),
            index,
            args,
        })
    }

    pub fn signature(&self) -> &Signature {
        self.class.declarations[self.index]
            .signature()
            .expect("validated platform declaration")
    }
    pub fn varargs(&self) -> bool {
        self.class.declarations[self.index].varargs
    }
}

pub(in crate::resolve) fn method(
    ty: &Ty,
    name: &str,
    arity: usize,
    release: Option<u16>,
) -> Option<Bound> {
    let mut result = None;
    let mut level = usize::MAX;
    for view in views(ty, release) {
        if view.level > level {
            break;
        }
        for (index, m) in view.decl.declarations.iter().enumerate() {
            if m.name.as_ref() != name || (view.level > 0 && view.decl.interface && m.is_static) {
                continue;
            }
            let shape = m.signature()?;
            if !(shape.inputs.len() == arity || m.varargs && arity + 1 >= shape.inputs.len()) {
                continue;
            }
            if result.is_some() {
                return None;
            }
            level = view.level;
            result = Some(Bound::bind(&view, index)?);
        }
    }
    result
}
