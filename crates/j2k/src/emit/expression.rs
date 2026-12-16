use super::*;

impl Writer<'_> {
    fn comma_list(&self, n: Node<'_>) -> Result<String> {
        named(n)
            .into_iter()
            .map(|e| self.expr(e))
            .collect::<Result<Vec<_>>>()
            .map(|v| v.join(", "))
    }
    pub(super) fn arguments(&self, n: Node<'_>) -> Result<String> {
        Ok(format!("({})", self.comma_list(n)?))
    }

    pub(super) fn initializer(&self, n: Node<'_>, ty: Node<'_>) -> Result<String> {
        if n.kind() == "array_initializer" {
            return self.array_values(n, field(ty, "element")?);
        }
        if n.kind() == "lambda_expression" || n.kind() == "method_reference" {
            return Ok(format!("{}({})", self.ty(ty, false)?, self.expr(n)?));
        }
        self.expr(n)
    }
    fn array_values(&self, values: Node<'_>, ty: Node<'_>) -> Result<String> {
        let raw = self.text(ty);
        let factory = if types::primitive(raw) {
            format!("{raw}ArrayOf")
        } else {
            "arrayOf".into()
        };
        Ok(format!("{factory}({})", self.comma_list(values)?))
    }
    fn new_array(&self, n: Node<'_>) -> Result<String> {
        let ty = field(n, "type")?;
        if let Some(values) = n.child_by_field_name("value") {
            return self.array_values(values, ty);
        }
        let dims = n
            .children_by_field_name("dimensions", &mut n.walk())
            .collect::<Vec<_>>();
        let [dim] = dims.as_slice() else {
            return unsupported(n);
        };
        let count = self.expr(first(*dim)?)?;
        let t = self.ty(ty, false)?;
        if types::primitive(self.text(ty)) {
            Ok(format!("{t}Array({count})"))
        } else {
            Ok(format!("arrayOfNulls<{t}>({count})"))
        }
    }
    fn declared(&self, n: Node<'_>) -> Option<&str> {
        Some(self.text(self.declaration(n)?.child_by_field_name("type")?))
    }
    pub(super) fn declaration<'n>(&self, n: Node<'n>) -> Option<Node<'n>> {
        let explicit =
            n.kind() == "field_access" && n.child_by_field_name("object")?.kind() == "this";
        let name = if explicit {
            self.text(n.child_by_field_name("field")?)
        } else if n.kind() == "identifier" {
            self.text(n)
        } else {
            return None;
        };
        let mut parent = n.parent();
        while let Some(ctx) = parent {
            let mut candidates = Vec::new();
            if explicit && ctx.kind() != "class_body" {
                parent = ctx.parent();
                continue;
            }
            if ctx.kind() == "enhanced_for_statement"
                && self.name(ctx).ok() == Some(name)
                && ctx
                    .child_by_field_name("body")
                    .is_some_and(|b| b.start_byte() <= n.start_byte())
            {
                return Some(ctx);
            }
            if let Some(args) = ctx.child_by_field_name("parameters") {
                candidates.extend(named(args))
            }
            if matches!(ctx.kind(), "block" | "class_body" | "constructor_body") {
                candidates.extend(ctx.named_children(&mut ctx.walk()).filter(|c| {
                    c.kind() == "field_declaration"
                        || (c.kind() == "local_variable_declaration"
                            && c.start_byte() < n.start_byte())
                }));
            }
            for node in candidates.iter().rev() {
                if (self.name(*node).is_ok_and(|s| s == name)
                    || node
                        .children_by_field_name("declarator", &mut node.walk())
                        .any(|v| self.name(v).is_ok_and(|s| s == name)))
                    && node.child_by_field_name("type").is_some()
                {
                    return Some(*node);
                }
            }
            parent = ctx.parent();
        }
        None
    }
    fn reference_value(&self, n: Node<'_>) -> bool {
        matches!(
            n.kind(),
            "string_literal"
                | "object_creation_expression"
                | "array_creation_expression"
                | "this"
                | "class_literal"
        ) || self.declared(n).is_some_and(|name| !types::primitive(name))
    }
    pub(super) fn deref(&self, n: Node<'_>) -> Result<String> {
        let mut out = self.expr(n)?;
        // A failed Java dereference must still throw, not become a safe call.
        if self
            .declared(n)
            .is_some_and(|t| !types::primitive(t) && t != "var")
            && !self
                .declaration(n)
                .is_some_and(|d| self.known_nonnull(n, d))
        {
            out.push_str("!!")
        }
        Ok(out)
    }
    pub(super) fn standard_math(&self, receiver: Node<'_>) -> bool {
        self.text(receiver) == "java.lang.Math"
            || (self.text(receiver) == "Math"
                && self.layout.builtin_math
                && self.declaration(receiver).is_none())
    }
    fn invoke(&self, n: Node<'_>) -> Result<String> {
        let holder = n.child_by_field_name("object");
        let name = self.name(n)?;
        let args = field(n, "arguments")?;
        let target = holder.map(|r| self.deref(r)).transpose()?;
        if let (Some(receiver), Some(target)) = (holder, target.as_ref()) {
            let count = args.named_child_count();
            match (self.text(receiver), name, count) {
                ("System.out", "println" | "print", _) => {
                    return Ok(format!("{name}{}", self.arguments(args)?));
                }
                (_, "abs" | "max" | "min", _) if self.standard_math(receiver) => {
                    return Ok(format!("kotlin.math.{name}{}", self.arguments(args)?));
                }
                ("Integer", "parseInt", 1) => {
                    return Ok(format!("{}!!.toInt()", self.expr(first(args)?)?));
                }
                ("String", "valueOf", 1) => {
                    return Ok(format!("java.lang.String.valueOf{}", self.arguments(args)?));
                }
                (_, "length", 0)
                    if self
                        .declared(receiver)
                        .is_some_and(|s| s == "String" || s == "CharSequence")
                        || receiver.kind() == "string_literal" =>
                {
                    return Ok(format!("{target}.length"));
                }
                (_, "size", 0)
                    if self.declared(receiver).is_some_and(|s| {
                        matches!(
                            s.split('<').next().unwrap_or(""),
                            "List"
                                | "Set"
                                | "Map"
                                | "ArrayList"
                                | "Collection"
                                | "HashMap"
                                | "HashSet"
                        )
                    }) =>
                {
                    return Ok(format!("{target}.size"));
                }
                (_, "trim", 0)
                    if self.declared(receiver) == Some("String")
                        || receiver.kind() == "string_literal" =>
                {
                    return Ok(format!("{target}.trim {{ it <= ' ' }}"));
                }
                (_, "charAt", 1)
                    if self.declared(receiver) == Some("String")
                        || receiver.kind() == "string_literal" =>
                {
                    return Ok(format!("{target}[{}]", self.expr(first(args)?)?));
                }
                _ => {}
            }
        }
        let prefix = target.map(|v| format!("{v}.")).unwrap_or_default();
        let generics = if let Some(node) = n.child_by_field_name("type_arguments") {
            let t = named(node)
                .into_iter()
                .map(|v| self.ty(v, false))
                .collect::<Result<Vec<_>>>()?;
            format!("<{}>", t.join(", "))
        } else {
            String::new()
        };
        Ok(format!(
            "{prefix}{}{generics}{}",
            identifier(name),
            self.arguments(args)?
        ))
    }
    fn binary(&self, n: Node<'_>) -> Result<String> {
        let left = field(n, "left")?;
        let right = field(n, "right")?;
        let op = self.text(field(n, "operator")?);
        let a = self.expr(left)?;
        let mut b = self.expr(right)?;
        if matches!(op, "+=" | "-=" | "*=" | "/=" | "%=")
            && self.declared(left) == Some("long")
            && matches!(self.declared(right), Some("int" | "byte" | "short"))
        {
            b.push_str(".toLong()");
        }
        let symbol = match op {
            "==" | "!=" if self.reference_value(left) && self.reference_value(right) => {
                if op == "==" { "===" } else { "!==" }
            }
            "&" => "and",
            "|" => "or",
            "^" => "xor",
            "<<" => "shl",
            ">>" => "shr",
            ">>>" => "ushr",
            _ => op,
        };
        if symbol
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        {
            return Ok(format!("({a} {symbol} {b})"));
        }
        Ok(format!("{a} {symbol} {b}"))
    }
}

impl Writer<'_> {
    pub(super) fn expr(&self, n: Node<'_>) -> Result<String> {
        self.budget.check()?;
        let raw = self.text(n);
        match n.kind() {
            "identifier" => Ok(identifier(raw)),
            "type_identifier" | "scoped_type_identifier" => self.ty(n, false),
            "true" | "false" | "null_literal" | "character_literal" | "this" | "super" => {
                Ok(raw.to_owned())
            }
            "decimal_integer_literal" | "hex_integer_literal" | "binary_integer_literal" => Ok(raw
                .strip_suffix('l')
                .map_or_else(|| raw.into(), |v| format!("{v}L"))),
            "decimal_floating_point_literal" => {
                let v = raw.trim_end_matches(['d', 'D']);
                Ok(if v.contains(['.', 'e', 'E', 'f', 'F']) {
                    v.to_owned()
                } else {
                    format!("{v}.0")
                })
            }
            "string_literal" if !raw.starts_with("\"\"\"") => Ok(raw.replace('$', "\\$")),
            "binary_expression" | "assignment_expression" => self.binary(n),
            "parenthesized_expression" => Ok(format!("({})", self.expr(first(n)?)?)),
            "object_creation_expression" if child(n, "class_body").is_none() => Ok(format!(
                "{}{}",
                self.ty(field(n, "type")?, false)?,
                self.arguments(field(n, "arguments")?)?
            )),
            "array_creation_expression" => self.new_array(n),
            "array_access" => Ok(format!(
                "{}[{}]",
                self.deref(field(n, "array")?)?,
                self.expr(field(n, "index")?)?
            )),
            "field_access" => {
                let obj = field(n, "object")?;
                let name = self.text(field(n, "field")?);
                let value =
                    if name == "length" && self.declared(obj).is_some_and(|t| t.ends_with("[]")) {
                        "size".into()
                    } else {
                        identifier(name)
                    };
                Ok(format!("{}.{value}", self.deref(obj)?))
            }
            "method_invocation" => self.invoke(n),
            "update_expression" => {
                let value = self.expr(first(n)?)?;
                if let Some(op) = raw.get(..2).filter(|op| matches!(*op, "++" | "--")) {
                    return Ok(format!("{op}{value}"));
                }
                if let Some(op) = raw
                    .get(raw.len().saturating_sub(2)..)
                    .filter(|op| matches!(*op, "++" | "--"))
                {
                    return Ok(format!("{value}{op}"));
                }
                unsupported(n)
            }
            "unary_expression" => {
                let op = self.text(field(n, "operator")?);
                let v = self.expr(field(n, "operand")?)?;
                if op == "~" {
                    Ok(format!("({v}).inv()"))
                } else {
                    Ok(format!("{op}{v}"))
                }
            }
            "ternary_expression" => {
                let choice = format!(
                    "if ({}) {} else {}",
                    self.expr(field(n, "condition")?)?,
                    self.expr(field(n, "consequence")?)?,
                    self.expr(field(n, "alternative")?)?
                );
                if n.parent().is_some_and(|p| {
                    matches!(
                        p.kind(),
                        "return_statement"
                            | "parenthesized_expression"
                            | "variable_declarator"
                            | "argument_list"
                    )
                }) {
                    Ok(choice)
                } else {
                    Ok(format!("({choice})"))
                }
            }
            "instanceof_expression" if n.child_by_field_name("name").is_none() => Ok(format!(
                "{} is {}",
                self.expr(field(n, "left")?)?,
                self.ty(field(n, "right")?, false)?
            )),
            "cast_expression" => {
                let ty = field(n, "type")?;
                let v = self.expr(field(n, "value")?)?;
                let kotlin = self.ty(ty, false)?;
                if types::primitive(self.text(ty)) {
                    Ok(format!("({v}).to{kotlin}()"))
                } else {
                    Ok(format!("({v} as {kotlin}?)"))
                }
            }
            "class_literal" => Ok(format!("{}::class.java", self.ty(first(n)?, false)?)),
            "element_value_pair" => Ok(format!(
                "{} = {}",
                self.text(field(n, "key")?),
                self.expr(field(n, "value")?)?
            )),
            "method_reference" => {
                let children = named(n);
                let [target, method] = children.as_slice() else {
                    return unsupported(n);
                };
                Ok(format!("{}::{}", self.expr(*target)?, self.expr(*method)?))
            }
            "lambda_expression" => {
                let params = field(n, "parameters")?;
                let body = field(n, "body")?;
                if body.kind() == "block" {
                    return unsupported(body);
                }
                let names = if params.kind() == "identifier" {
                    identifier(self.text(params))
                } else {
                    named(params)
                        .into_iter()
                        .map(|p| identifier(self.name(p).unwrap_or_else(|_| self.text(p))))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let arrow = if names.is_empty() {
                    String::new()
                } else {
                    format!("{names} -> ")
                };
                Ok(format!("{{ {arrow}{} }}", self.expr(body)?))
            }
            _ => unsupported(n),
        }
    }
}
