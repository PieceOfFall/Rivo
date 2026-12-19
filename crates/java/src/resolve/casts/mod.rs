//! Java cast elision is a property of the enclosing expression. A widening
//! conversion alone says nothing about overloads, boxing or numeric promotion.
mod calls;

use super::{Resolver, SymbolId, Ty, functional::platform, standalone::complete};
use tree_sitter::Node;

fn context(mut node: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    for _ in 0..48 {
        let parent = node.parent()?;
        if parent.kind() != "parenthesized_expression" {
            return Some((node, parent));
        }
        node = parent;
    }
    None
}

fn core(mut node: Node<'_>) -> Option<Node<'_>> {
    for _ in 0..48 {
        if node.kind() != "parenthesized_expression" {
            return Some(node);
        }
        node = node
            .named_children(&mut node.walk())
            .find(|n| !n.is_extra())?;
    }
    None
}

impl Resolver<'_> {
    fn mentions_type_variable(&self, owner: SymbolId, ty: &Ty) -> bool {
        self.erased_variable(owner, &ty.name).is_some()
            || ty
                .args
                .iter()
                .any(|arg| self.mentions_type_variable(owner, arg))
    }

    /// Check a cast against its actual target context. Missing type information
    /// never provides evidence that the programmer can omit the conversion.
    pub fn redundant_cast(&mut self, owner: SymbolId, text: &str, cast: Node<'_>) -> bool {
        self.cast_elision(owner, text, cast) == Some(true)
    }

    fn cast_elision(&mut self, owner: SymbolId, text: &str, cast: Node<'_>) -> Option<bool> {
        let target = cast.child_by_field_name("type")?;
        let value = cast.child_by_field_name("value")?;
        let source = text.get(target.byte_range())?;
        if cast.kind() != "cast_expression"
            || source.contains(['@', '?'])
            || cast
                .named_children(&mut cast.walk())
                .filter(|n| !n.is_extra())
                .count()
                != 2
        {
            // Preserve annotated and intersection casts.
            return None;
        }
        let to = self
            .checked_ty_at(
                owner.file,
                Some(owner.local),
                source,
                target.start_byte() as u32,
            )
            .ok()?;
        if !complete(&to) || self.erased_variable(owner, &to.name).is_some() {
            return None;
        }
        // A raw cast may deliberately drop invariant type arguments, e.g.
        // (Map) System.getenv() assigned to a Map<String, Object>. A raw
        // navigation result does not establish that the cast can be removed.
        if !to.primitive_element() && to.args.is_empty() {
            let generic = if let Some(id) = self.class(&to) {
                !self.db.symbol(id).type_params.is_empty()
            } else {
                platform::views(&Ty::named(&to.name), self.db.release(owner.file))
                    .next()
                    .is_some_and(|view| !view.decl.parameters.is_empty())
            };
            if generic {
                return None;
            }
        }
        let (expr, parent) = context(cast)?;
        let operand = core(value)?;
        if operand.kind() == "lambda_expression" {
            let expected = self.cast_destination(owner, text, parent)?;
            return Some(
                expected == to
                    && self.possible_functional_target(
                        owner.file,
                        operand.start_byte() as u32,
                        &to,
                        self.db.release(owner.file),
                    ),
            );
        }
        let null = operand.kind() == "null_literal";
        let from = if null {
            Ty::named("<null>")
        } else {
            self.cast_operand_type(owner, text, operand)?
        };
        if from == to {
            // Unbound callee type parameters with the same short name (e.g. `<E> Stream<E> of(...)`
            // called inside `<E> Stream<E> instancesOf(...)`) must not be treated as identical.
            if operand.kind() == "method_invocation" && self.mentions_type_variable(owner, &to) {
                return None;
            }
            let static_call = parent.kind() == "method_invocation"
                && parent.child_by_field_name("object") == Some(expr)
                && self.static_receiver(owner.file, parent);
            return Some(!static_call);
        }
        // The navigation resolver erases some type arguments. Do not rely
        // on that projection to prove a wildcard or unchecked conversion.
        // A `null` literal has no generic arguments of its own, so `cast_argument`
        // can still verify whether removing `(Foo<T>)` preserves overload selection.
        if !null && (!from.args.is_empty() || !to.args.is_empty()) {
            return None;
        }
        self.conversion_at(&from, &to, self.db.release(owner.file))?;
        match parent.kind() {
            "synchronized_statement" => Some(!null && !from.primitive()),
            "binary_expression"
                if null
                    && matches!(parent.child_by_field_name("operator")?.kind(), "==" | "!=") =>
            {
                let left = parent.child_by_field_name("left")?;
                let other = if left == expr {
                    parent.child_by_field_name("right")?
                } else {
                    left
                };
                Some(
                    core(other)?.kind() == "null_literal"
                        || !self
                            .standalone(owner, text, other, 0, &mut 1024)?
                            .primitive(),
                )
            }
            "method_invocation" if !null && parent.child_by_field_name("object")? == expr => {
                self.cast_receiver(owner.file, parent, &from, &to)
            }
            "argument_list" => self.cast_argument(owner.file, parent, expr, &from, &to),
            _ => {
                let expected = self.cast_destination(owner, text, parent)?;
                self.same_conversion(owner, &from, &to, &expected)
            }
        }
    }

    fn cast_destination(&mut self, owner: SymbolId, text: &str, parent: Node<'_>) -> Option<Ty> {
        let name = match parent.kind() {
            "return_statement" => &self.db.symbol(owner).ty,
            "variable_declarator" => {
                if parent.child_by_field_name("dimensions").is_some() {
                    return None;
                }
                let node = parent.parent()?.child_by_field_name("type")?;
                text.get(node.byte_range())?
            }
            "assignment_expression" if parent.child_by_field_name("operator")?.kind() == "=" => {
                return self.standalone(
                    owner,
                    text,
                    parent.child_by_field_name("left")?,
                    0,
                    &mut 128,
                );
            }
            _ => return None,
        };
        let expected = self
            .checked_ty_at(
                owner.file,
                Some(owner.local),
                name,
                parent.start_byte() as u32,
            )
            .ok()?;
        complete(&expected).then_some(expected)
    }

    fn same_conversion(&self, owner: SymbolId, from: &Ty, via: &Ty, expected: &Ty) -> Option<bool> {
        if !expected.args.is_empty() {
            return None;
        }
        let release = self.db.release(owner.file);
        self.conversion_at(from, expected, release)?;
        self.conversion_at(via, expected, release)?;
        if via == expected {
            return Some(true);
        }
        // An intermediate primitive can change rounding or the boxed type.
        // An intermediate wrapper can force an observable null unboxing.
        if via.primitive() || expected.primitive() {
            return None;
        }
        Some(!from.primitive() || from.boxed() == *via)
    }
}
