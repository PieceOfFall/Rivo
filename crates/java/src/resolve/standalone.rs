//! A local variable needs a denotable type before its surrounding assignment
//! or invocation is considered. Decline poly expressions with no unique type.
use super::{Resolver, SymbolId, Ty, conversion::unbox};
use rivo_syntax::{Expr, Lang, Promotion, UseKind, expression};
use tree_sitter::Node;

pub(super) fn complete(ty: &Ty) -> bool {
    !ty.unknown()
        && !matches!(
            ty.identity,
            super::types::Identity::Capture | super::types::Identity::Intersection
        )
        && !ty.name.starts_with('<')
        && !matches!(ty.name.as_str(), "void" | "?" | "var")
        && ty.args.iter().all(complete)
}

fn promoted(ty: &Ty) -> Option<&'static str> {
    if ty.dims != 0 {
        return None;
    }
    match unbox(&ty.name) {
        "byte" | "short" | "char" | "int" => Some("int"),
        "long" => Some("long"),
        "float" => Some("float"),
        "double" => Some("double"),
        _ => None,
    }
}

pub(super) fn result_type(op: Promotion, lhs: Ty, rhs: Ty) -> Option<Ty> {
    let scalar = |t: &Ty, name: &str| t.dims == 0 && t.name == name;
    match op {
        Promotion::Sum if scalar(&lhs, "String") || scalar(&rhs, "String") => {
            Some(Ty::named("String"))
        }
        Promotion::Boolean => Some(Ty::named("boolean")),
        Promotion::Bitwise if unbox(&lhs.name) == "boolean" && unbox(&rhs.name) == "boolean" => {
            Some(Ty::named("boolean"))
        }
        Promotion::Shift | Promotion::Unary => Some(Ty::named(promoted(&lhs)?)),
        Promotion::Sum | Promotion::Numeric | Promotion::Bitwise => {
            let inputs = [promoted(&lhs)?, promoted(&rhs)?];
            ["double", "float", "long", "int"]
                .into_iter()
                .find(|v| inputs.contains(v))
                .map(Ty::named)
        }
    }
}

impl Resolver<'_> {
    /// Operand type after JLS 5.6 numeric promotion, independent of the
    /// operator result. A comparison returns boolean even for long operands.
    pub fn numeric_promotion(
        &mut self,
        file: u32,
        at: u32,
        left: &Expr,
        right: Option<&Expr>,
    ) -> Option<String> {
        let mut operand = |value: &Expr| {
            let ty = self.expr_ty_at(file, None, value, at);
            (ty.primitive() || self.platform_type(&ty)).then_some(ty)
        };
        let lhs = operand(left)?;
        let Some(rhs) = right else {
            return promoted(&lhs).map(str::to_owned);
        };
        result_type(Promotion::Numeric, lhs, operand(rhs)?).map(|ty| ty.name)
    }

    /// Infer the type of an isolated Java expression, retaining scope type
    /// parameters and using Java numeric promotion rather than a target type.
    /// Returns (canonical type, source spelling). Shorten only names that
    /// already resolve identically in the destination without adding imports.
    pub fn standalone_type(
        &mut self,
        owner: SymbolId,
        source: &str,
        node: Node<'_>,
    ) -> Option<(String, String)> {
        let mut ty = self.standalone(owner, source, node, 0, &mut 1024)?;
        if !complete(&ty) {
            return None;
        }
        let full = ty.display();
        self.shorten(owner, &mut ty);
        Some((full, ty.display()))
    }

    fn shorten(&self, owner: SymbolId, ty: &mut Ty) {
        for arg in &mut ty.args {
            self.shorten(owner, arg);
        }
        let Some((package, name)) = ty.name.rsplit_once('.') else {
            return;
        };
        let unit = self.db.unit(owner.file);
        if (package == unit.package
            || unit
                .imports
                .iter()
                .any(|i| !i.is_static && i.path == ty.name))
            && self.type_name(owner, name) == ty.name
        {
            ty.name = name.to_owned();
        }
    }

    pub(super) fn standalone(
        &mut self,
        owner: SymbolId,
        source: &str,
        node: Node<'_>,
        depth: usize,
        left: &mut usize,
    ) -> Option<Ty> {
        *left = left.checked_sub(1)?;
        if depth >= 48 {
            return None;
        }
        let field = |name: &str| node.child_by_field_name(name);
        let op = || rivo_syntax::Operator::for_node(node).map(|v| v.promotion());
        let child = |n: Node<'_>, this: &mut Self, left: &mut usize| {
            this.standalone(owner, source, n, depth + 1, left)
        };
        match node.kind() {
            "parenthesized_expression" => {
                return child(
                    node.named_children(&mut node.walk())
                        .find(|n| !n.is_extra())?,
                    self,
                    left,
                );
            }
            "binary_expression" => {
                let a = child(field("left")?, self, left)?;
                let b = child(field("right")?, self, left)?;
                return result_type(op()?, a, b);
            }
            "unary_expression" => {
                let v = child(field("operand")?, self, left)?;
                return result_type(op()?, v, Ty::default());
            }
            "instanceof_expression" => return Some(Ty::named("boolean")),
            "array_access" => {
                let mut array = child(field("array")?, self, left)?;
                array.dims = array.dims.checked_sub(1)?;
                return Some(array);
            }
            "field_access" if source.get(field("field")?.byte_range())? == "length" => {
                if child(field("object")?, self, left).is_some_and(|v| v.dims > 0) {
                    return Some(Ty::named("int"));
                }
            }
            "class_literal" | "method_reference" | "lambda_expression" | "null_literal" => {
                return None;
            }
            "object_creation_expression"
                if source.get(field("type")?.byte_range())?.contains("<>")
                    || node
                        .named_children(&mut node.walk())
                        .any(|c| c.kind() == "class_body") =>
            {
                return None;
            }
            _ => {}
        }
        let value = expression(Lang::Java, source, Some(node));
        if let Expr::Ref(start) = value {
            let id = self.db.reference_at(owner.file, start)?;
            let r = self.db.reference(id);
            let resolved = self.resolve(id);
            if let Some(d) = resolved.def {
                let sym = self.db.symbol(d.symbol);
                let declared = if let Some(p) = d.parameter {
                    &sym.params.get(p as usize)?.ty
                } else {
                    &sym.ty
                };
                if declared.contains('?') {
                    // The resolver projects wildcard bounds for navigation.
                    // A write must preserve the original capture instead.
                    return None;
                }
                if d.parameter.is_none()
                    && (sym.kind.is_type()
                        || (r.kind == UseKind::Call && !sym.type_params.is_empty()))
                {
                    return None;
                }
            } else if r.kind != UseKind::Call || !resolved.ambiguous.is_empty() {
                return None;
            } else {
                let receiver = self.receiver(id.file, r);
                if !self.platform_type(&receiver)
                    || !rivo_java_se::is_platform_type(&receiver.name)
                    || self.target_dependent_call(id, &receiver)
                {
                    return None;
                }
            }
            return complete(&resolved.ty).then_some(resolved.ty);
        }
        let ty = self.expr_ty(owner.file, Some(owner.local), &value);
        complete(&ty).then_some(ty)
    }
}
