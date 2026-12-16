use super::{Bindings, Expr, Kind, Resolver, SymbolId, Ty};

impl Resolver<'_> {
    /// Evaluate an integral Java constant expression without treating
    /// unknown values or non-final variables as constants.
    pub fn constant_int(&mut self, file: u32, value: &Expr) -> Option<i32> {
        match self.integral_constant(file, value, 0, &mut 256) {
            Constant::Known(n) => Some(n),
            Constant::Unknown | Constant::Runtime => None,
        }
    }

    // Assignment contexts permit a representable byte, short, char or
    // int constant to narrow, then optionally box. Invocation contexts do not.
    fn narrowing_allowed(&mut self, file: u32, value: &Expr, from: &Ty, to: &Ty) -> bool {
        if !from.primitive()
            || to.dims != 0
            || !matches!(from.name.as_str(), "int" | "char" | "byte" | "short")
            || !matches!(
                to.name.as_str(),
                "byte" | "Byte" | "short" | "Short" | "char" | "Character"
            )
        {
            return false;
        }
        match self.integral_constant(file, value, 0, &mut 256) {
            Constant::Known(v) => match to.name.as_str() {
                "byte" | "Byte" => i8::try_from(v).is_ok(),
                "short" | "Short" => i16::try_from(v).is_ok(),
                "char" | "Character" => u16::try_from(v).is_ok(),
                _ => false,
            },
            Constant::Unknown => true,
            Constant::Runtime => false,
        }
    }

    // Follow final primitive variables in their own source unit. A reference to
    // a parameter, boxed value or method result precludes constant narrowing.
    fn integral_constant(
        &mut self,
        file: u32,
        value: &Expr,
        depth: usize,
        left: &mut usize,
    ) -> Constant {
        use Constant::*;
        if depth >= 32 || *left == 0 {
            return Unknown;
        }
        *left -= 1;
        match value {
            Expr::Integral(n) => Known(n.value()),
            Expr::Ref(start) => {
                let Some(id) = self.db.reference_at(file, *start) else {
                    return Unknown;
                };
                let Some(d) = self.definition(id) else {
                    return if self.db.reference(id).kind == rivo_syntax::UseKind::Call {
                        Runtime
                    } else {
                        Unknown
                    };
                };
                let s = self.db.symbol(d.symbol);
                if d.parameter.is_some()
                    || s.kind.callable()
                    || !(s.kind == Kind::Constant || s.has_flag("final"))
                {
                    return Runtime;
                }
                if s.ty == "var" && s.value == Expr::Unknown {
                    return Unknown;
                }
                if !matches!(s.ty.as_str(), "int" | "byte" | "short" | "char" | "var") {
                    return Runtime;
                }
                self.integral_constant(d.symbol.file, &s.value, depth + 1, left)
            }
            Expr::Operation(op) => {
                let a = self.integral_constant(file, &op.left, depth + 1, left);
                let b = if op.operator.promotion() == rivo_syntax::Promotion::Unary {
                    Known(0)
                } else {
                    self.integral_constant(file, &op.right, depth + 1, left)
                };
                match (a, b) {
                    (Known(a), Known(b)) => op.operator.int_result(a, b).map_or(Unknown, Known),
                    (Runtime, _) | (_, Runtime) => Runtime,
                    _ => Unknown,
                }
            }
            Expr::Unknown | Expr::Typed(_) => Unknown,
            _ => Runtime,
        }
    }

    /// Only report a mismatch when both sides have sufficient type evidence.
    /// External inheritance, captures and target-typed expressions need a
    /// compiler or dependency model and are not treated as hard errors here.
    pub fn assignment_mismatch(
        &mut self,
        owner: SymbolId,
        expected: &str,
        value: &Expr,
    ) -> Option<(String, String)> {
        let from = self.expr_ty(owner.file, Some(owner.local), value);
        let to = self.ty(owner.file, Some(owner.local), expected, &Bindings::new());
        if from.unknown()
            || to.unknown()
            || self
                .conversion_at(&from, &to, self.db.release(owner.file))
                .is_some()
            || self.narrowing_allowed(owner.file, value, &from, &to)
        {
            return None;
        }
        let known = |ty: &Ty| {
            ty.primitive_element()
                || matches!(
                    ty.name.as_str(),
                    "String"
                        | "Boolean"
                        | "Integer"
                        | "Double"
                        | "Float"
                        | "Long"
                        | "Character"
                        | "Byte"
                        | "Short"
                        | "Object"
                        | "<null>"
                )
        };
        if known(&from) && known(&to) {
            let source = if from.name == "<null>" {
                "null".to_owned()
            } else {
                from.display()
            };
            return Some((source, to.display()));
        }
        None
    }
}

enum Constant {
    Known(i32),
    Runtime,
    Unknown,
}
