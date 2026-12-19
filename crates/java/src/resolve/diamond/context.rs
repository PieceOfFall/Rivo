//! Parentheses and poly conditionals pass a target type down to the
//! creation. Using the new instance as a receiver does not.
use super::{Resolver, SymbolId, Ty, platform};
use crate::resolve::applicability::infer;
use rivo_syntax::{Expr, Lang, expression};
use tree_sitter::Node;

impl Resolver<'_> {
    pub(super) fn diamond_target(
        &mut self,
        file: u32,
        owner: Option<u32>,
        current: Node<'_>,
        source: &str,
    ) -> Option<Ty> {
        self.expected_in_context(file, owner, current, source, 0)
    }

    fn expected_in_context(
        &mut self,
        file: u32,
        owner: Option<u32>,
        mut current: Node<'_>,
        source: &str,
        depth: u8,
    ) -> Option<Ty> {
        if depth > 12 {
            return None;
        }
        let at = current.start_byte() as u32;
        let poly = self.db.release(file).is_none_or(|v| v >= 8);
        let mut parent = current.parent()?;
        while parent.kind() == "parenthesized_expression"
            || (poly
                && parent.kind() == "ternary_expression"
                && parent.child_by_field_name("condition") != Some(current))
        {
            current = parent;
            parent = current.parent()?;
        }
        let target = match parent.kind() {
            "variable_declarator" if parent.child_by_field_name("value") == Some(current) => {
                parent.parent()?.child_by_field_name("type")?
            }
            "assignment_expression"
                if parent.child_by_field_name("right") == Some(current)
                    && parent
                        .child_by_field_name("operator")
                        .is_some_and(|op| op.kind() == "=") =>
            {
                let lhs = expression(Lang::Java, source, parent.child_by_field_name("left"));
                return Some(self.expr_ty_at(file, owner, &lhs, at));
            }
            "return_statement" => {
                let mut scope = parent.parent()?;
                loop {
                    match scope.kind() {
                        "method_declaration" => break scope.child_by_field_name("type")?,
                        "lambda_expression" | "class_body" | "constructor_declaration" => {
                            return None;
                        }
                        _ => scope = scope.parent()?,
                    }
                }
            }
            "argument_list" if poly => {
                let pos = parent
                    .named_children(&mut parent.walk())
                    .filter(|n| !n.is_extra())
                    .position(|n| n == current)?;
                let call = parent.parent()?;
                if matches!(
                    call.kind(),
                    "explicit_constructor_invocation" | "object_creation_expression"
                ) {
                    let receiver = if call.kind() == "explicit_constructor_invocation" {
                        let class = self.constructor_owner(SymbolId {
                            file,
                            local: owner?,
                        })?;
                        let ty = self.declaration_type(class);
                        if call.child_by_field_name("constructor")?.kind() == "super" {
                            self.immediate_parents(class, &ty).into_iter().next()?
                        } else {
                            ty
                        }
                    } else {
                        let name = source.get(call.child_by_field_name("type")?.byte_range())?;
                        let mut ty = self.checked_ty_at(file, owner, name, at).ok()?;
                        if name.ends_with("<>") {
                            let expected =
                                self.expected_in_context(file, owner, call, source, depth + 1)?;
                            if expected.name != ty.name {
                                return None;
                            }
                            ty = expected;
                        }
                        ty
                    };
                    let expressions: Vec<_> = parent
                        .named_children(&mut parent.walk())
                        .filter(|n| !n.is_extra())
                        .map(|arg| expression(Lang::Java, source, Some(arg)))
                        .collect();
                    let actuals: Vec<_> = expressions
                        .iter()
                        .map(|e| self.expr_ty_at(file, owner, e, at))
                        .collect();
                    if self.class(&receiver).is_none() {
                        return self.platform_target(file, &receiver, "<init>", &actuals, pos);
                    }
                    let ctor = self.select_constructor(file, &receiver, &actuals, &expressions)?;
                    let class = self.db.owner_type(ctor)?;
                    let param = self.db.symbol(ctor).params.get(pos)?;
                    return Some(self.ty(
                        ctor.file,
                        Some(ctor.local),
                        &param.ty,
                        &self.class_params(class, &receiver),
                    ));
                }
                return self.other_arguments(file, call, pos);
            }
            _ => return None,
        };
        let text = source.get(target.byte_range())?;
        if text == "var" {
            return None;
        }
        self.checked_ty_at(file, owner, text, at).ok()
    }

    fn platform_target(
        &self,
        file: u32,
        receiver: &Ty,
        name: &str,
        actuals: &[Ty],
        position: usize,
    ) -> Option<Ty> {
        let bound = self.select_platform(
            self.db.release(file),
            receiver,
            name,
            actuals,
            None,
            platform::Bound::bind,
        )?;
        let formal = bound.signature().inputs.get(position)?;
        platform::expand(formal, &bound.args)
    }

    fn other_arguments(&mut self, file: u32, call: Node<'_>, position: usize) -> Option<Ty> {
        let id = self
            .db
            .reference_at(file, call.child_by_field_name("name")?.start_byte() as u32)?;
        let site = self.db.reference(id);
        let receiver = if site.receiver == Expr::Unqualified {
            self.expr_ty(file, site.owner(), &Expr::This)
        } else {
            self.receiver(file, site)
        };
        if self.platform_type(&receiver) && rivo_java_se::is_platform_type(&receiver.name) {
            let args = self.arguments(file, site);
            return self.platform_target(file, &receiver, &site.name, &args, position);
        }
        let method = self.definition(id)?.symbol;
        let symbol = self.db.symbol(method);
        let owner = self.db.owner_type(method)?;
        let mut map = self
            .lineage(&receiver)
            .into_iter()
            .find(|(id, _, _)| *id == owner)
            .map(|(_, ty, _)| self.class_params(owner, &ty))
            .unwrap_or_default();
        map.retain(|name, _| !symbol.type_params.contains(name));
        if !symbol.type_params.is_empty()
            && !self.bind_explicit(
                file,
                site,
                symbol.type_params.iter().map(String::as_str),
                &mut map,
            )?
        {
            // The argument under test cannot justify its own target type.
            for (i, (param, arg)) in symbol.params.iter().zip(&site.args).enumerate() {
                if position != i && !matches!(arg, Expr::Functional(_)) {
                    let formal = self.ty(method.file, symbol.owner, &param.ty, &map);
                    let actual = self.expr_ty_at(file, site.owner(), arg, site.at.start);
                    infer(symbol, &formal, &actual, &mut map);
                }
            }
            if !symbol.type_params.iter().all(|v| map.contains_key(v)) {
                return None;
            }
        }
        let param = symbol.params.get(position)?;
        Some(self.ty(method.file, symbol.owner, &param.ty, &map))
    }
}
