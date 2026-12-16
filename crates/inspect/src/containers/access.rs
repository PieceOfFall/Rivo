//! Resolve each use once. Map views have their own Collection operations,
//! but these operations modify the backing map and share its size.
use super::{
    Family,
    origin::{self, Seed},
};
use crate::flow::children;
use rivo_java::Resolver;
use tree_sitter::Node;

#[derive(Clone, Copy)]
pub(super) enum Action<'t> {
    Method {
        name: Node<'t>,
        arity: usize,
        used: bool,
        indexed: bool,
    },
    Iterate,
    Copy,
    Print,
    Replace,
    Utility,
    Escape,
}

#[derive(Clone, Copy)]
pub(super) struct Usage<'t> {
    pub object: Node<'t>,
    pub action: Action<'t>,
    pub view: bool,
}

impl<'t> Usage<'t> {
    pub fn name<'s>(&self, text: &'s str) -> Option<&'s str> {
        let Action::Method { name, .. } = self.action else {
            return None;
        };
        Some(&text[name.byte_range()])
    }

    pub fn call(&self) -> Option<Node<'t>> {
        let Action::Method { name, .. } = self.action else {
            return None;
        };
        name.parent()
    }

    pub fn family(&self, original: Family) -> Family {
        if self.view {
            Family::Collection
        } else {
            original
        }
    }

    pub fn redundant(&self, family: Family, text: &str) -> bool {
        if matches!(self.action, Action::Iterate) {
            return true;
        }
        self.name(text).is_some_and(|n| {
            self.family(family).redundant(n)
                && !(n == "remove" && matches!(self.action, Action::Method { arity: 0, .. }))
        })
    }

    pub fn bind(r: &mut Resolver<'_>, file: u32, object: Node<'t>) -> Self {
        bind(r, file, object).unwrap_or(Self {
            object,
            action: Action::Escape,
            view: false,
        })
    }
}

fn bind<'t>(r: &mut Resolver<'_>, file: u32, mut object: Node<'t>) -> Option<Usage<'t>> {
    let original = object;
    let mut node = object;
    loop {
        let parent = node.parent()?;
        let action = match parent.kind() {
            "parenthesized_expression" => {
                node = parent;
                continue;
            }
            "enhanced_for_statement" if parent.child_by_field_name("value")? == node => {
                Action::Iterate
            }
            "method_reference" if children(parent).next()? == node => {
                let name = children(parent).last()?;
                let id = r.db.reference_at(file, name.start_byte() as u32)?;
                let api = r.api_method(id, None)?;
                if api.is_static || api.name != "clear" {
                    return None;
                }
                Action::Method {
                    name,
                    arity: api.params.len(),
                    used: false,
                    indexed: false,
                }
            }
            "method_invocation" if parent.child_by_field_name("object")? == node => {
                let name = parent.child_by_field_name("name")?;
                let id = r.db.reference_at(file, name.start_byte() as u32)?;
                let api = r.api_method(id, None)?;
                if api.is_static {
                    return None;
                }
                if matches!(api.name.as_str(), "keySet" | "values" | "entrySet")
                    && Family::platform(&api.owner, r.db.release(file)) == Some(Family::Map)
                    && parent.parent().is_some_and(|p| {
                        matches!(p.kind(), "enhanced_for_statement" | "method_invocation")
                    })
                {
                    object = parent;
                    node = parent;
                    continue;
                }
                let context = parent.parent()?;
                let used = match context.kind() {
                    "expression_statement" => false,
                    "lambda_expression" => !r.functional_returns_void(
                        file,
                        r.db.reference(id).owner(),
                        context.start_byte() as u32,
                    ),
                    _ => true,
                };
                Action::Method {
                    name,
                    arity: api.params.len(),
                    used,
                    indexed: matches!(api.name.as_str(), "get" | "remove")
                        && api.params.first().is_some_and(|t| t == "int")
                        && rivo_java_se::reference_assignable(
                            &api.owner,
                            "java.util.List",
                            r.db.release(file),
                        ) == Some(true),
                }
            }
            "assignment_expression" if parent.child_by_field_name("left")? == node => {
                let rhs = parent.child_by_field_name("right")?;
                if origin::resolve(r, file, rhs)?.seed != Seed::Empty {
                    return None;
                }
                Action::Replace
            }
            "argument_list" => argument(r, file, parent, node)?,
            _ => return None,
        };
        return Some(Usage {
            object,
            action,
            view: original != object,
        });
    }
}

fn argument<'t>(
    r: &mut Resolver<'_>,
    file: u32,
    args: Node<'t>,
    node: Node<'t>,
) -> Option<Action<'t>> {
    let call = args.parent()?;
    if call.kind() == "object_creation_expression"
        && origin::resolve(r, file, call)?.seed == Seed::Copied
        && children(args).count() == 1
    {
        return Some(Action::Copy);
    }
    if call.kind() != "method_invocation" || children(args).next()? != node {
        return None;
    }
    let name = call.child_by_field_name("name")?;
    let id = r.db.reference_at(file, name.start_byte() as u32)?;
    if matches!(r.db.reference(id).name.as_str(), "print" | "println")
        && crate::console::stream(r, file, call).is_some()
    {
        return Some(Action::Print);
    }
    let api = r.api_method(id, None)?;
    match (api.owner.as_str(), api.name.as_str()) {
        ("java.io.PrintStream", "print" | "println") => Some(Action::Print),
        ("java.util.Collections", "addAll" | "sort") => Some(Action::Utility),
        _ => None,
    }
}
