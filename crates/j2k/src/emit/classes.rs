use super::{
    properties::{Properties, Property},
    *,
};

pub(super) fn visibility(n: Node<'_>) -> &'static str {
    if modifier(n, "private") {
        "private "
    } else if modifier(n, "protected") {
        "protected "
    } else {
        ""
    }
}

impl Writer<'_> {
    pub(super) fn class(&mut self, n: Node<'_>) -> Result<()> {
        self.budget.check()?;
        let body = field(n, "body")?;
        ensure!(
            body.named_child_count() <= 4096,
            "Too many declarations in one class"
        );
        let shape = self.shape(n, body)?;
        let mut properties = self.properties(body)?;
        self.annotations(n)?;
        let record = n.kind() == "record_declaration";
        let nested = n.parent().is_some_and(|p| p.kind() == "class_body");
        let mut header = visibility(n).to_owned();
        if nested && !modifier(n, "static") && n.kind() == "class_declaration" {
            header.push_str("inner ");
        }
        let kind = match n.kind() {
            "interface_declaration" => "interface",
            "enum_declaration" => "enum class",
            "record_declaration" => "data class",
            _ if modifier(n, "abstract") => "abstract class",
            _ if shape.singleton => "object",
            _ if shape.open => "open class",
            _ => "class",
        };
        header.push_str(&format!(
            "{kind} {}{}",
            identifier(self.name(n)?),
            self.params(n)?
        ));
        if record {
            let mut fields = vec![];
            for p in named(field(n, "parameters")?) {
                let prop = identifier(self.name(p)?);
                let ty = self.ty(field(p, "type")?, !self.nonnull(p))?;
                fields.push(format!("@get:JvmName(\"{prop}\") val {prop}: {ty}"));
            }
            ensure!(
                !fields.is_empty(),
                "A Kotlin data class needs a constructor property"
            );
            properties.constructor = format!("({})", fields.join(", "));
        }
        header.push_str(&properties.constructor);
        let mut parents = vec![];
        if let Some(parent) = n.child_by_field_name("superclass") {
            let mut ty = self.ty(first(parent)?, false)?;
            if child(body, "constructor_declaration").is_none()
                || !properties.constructor.is_empty()
            {
                ty.push_str("()")
            }
            parents.push(ty);
        }
        if let Some(interfaces) = n
            .child_by_field_name("interfaces")
            .or_else(|| child(n, "extends_interfaces"))
        {
            for interface in named(first(interfaces)?) {
                parents.push(self.ty(interface, false)?)
            }
        }
        if !parents.is_empty() {
            header.push_str(&format!(" : {}", parents.join(", ")))
        }
        let mut normal = vec![];
        let mut companion = vec![];
        let mut constants = vec![];
        let mut comments = vec![];
        for member in named(body) {
            if properties.skip.contains(&member.start_byte())
                || (shape.singleton && member.kind() == "constructor_declaration")
            {
                continue;
            }
            if comment(member) {
                comments.push(member);
                continue;
            }
            if member.kind() == "enum_constant" {
                if member.child_by_field_name("body").is_some() {
                    return unsupported(member);
                }
                let mut value = identifier(self.name(member)?);
                if let Some(args) = member.child_by_field_name("arguments") {
                    value.push_str(&self.arguments(args)?);
                }
                constants.push(value);
                continue;
            }
            let into = if shape.singleton {
                &mut normal
            } else if member.kind() == "static_initializer"
                || member.kind() == "constant_declaration"
                || (modifier(member, "static")
                    && matches!(member.kind(), "field_declaration" | "method_declaration"))
            {
                &mut companion
            } else {
                &mut normal
            };
            into.append(&mut comments);
            into.push(member);
        }
        normal.append(&mut comments);
        if normal.is_empty()
            && companion.is_empty()
            && constants.is_empty()
            && n.kind() != "enum_declaration"
        {
            self.line(header);
            return Ok(());
        }
        self.line(format!("{header} {{"));
        self.depth += 1;
        if !constants.is_empty() {
            let suffix = if normal.is_empty() && companion.is_empty() {
                ""
            } else {
                ";"
            };
            self.line(format!("{}{suffix}", constants.join(", ")));
        }
        self.members(&normal, &properties, false, shape.open)?;
        if !companion.is_empty() {
            if !normal.is_empty() {
                self.space()
            }
            self.line("companion object {");
            self.depth += 1;
            self.members(&companion, &properties, true, false)?;
            self.depth -= 1;
            self.line("}");
        }
        self.depth -= 1;
        self.line("}");
        Ok(())
    }

    fn members(
        &mut self,
        members: &[Node<'_>],
        properties: &Properties,
        companion: bool,
        opened: bool,
    ) -> Result<()> {
        let mut previous = "";
        let mut compact = false;
        for &m in members {
            self.budget.check()?;
            if !previous.is_empty()
                && !matches!(previous, "line_comment" | "block_comment")
                && !compact
                && !(previous == "field_declaration" && m.kind() == "field_declaration")
            {
                self.space()
            }
            match m.kind() {
                "method_declaration" | "constructor_declaration" => {
                    self.method(m, companion, opened)?
                }
                "class_declaration"
                | "enum_declaration"
                | "interface_declaration"
                | "record_declaration" => self.class(m)?,
                "field_declaration" | "constant_declaration" => {
                    self.field_declaration(m, properties.fields.get(&m.start_byte()), companion)?
                }
                "static_initializer" => self.braced("init", first(m)?)?,
                "block" => self.braced("init", m)?,
                "enum_body_declarations" => {
                    self.members(&named(m), properties, companion, opened)?
                }
                _ if comment(m) => self.line(self.text(m)),
                _ => return unsupported(m),
            }
            compact = m.kind() == "field_declaration"
                && !matches!(
                    properties.fields.get(&m.start_byte()),
                    Some(Property::PrivateSet | Property::Bounded { .. })
                );
            previous = m.kind();
        }
        Ok(())
    }

    pub(super) fn field_nullable(&self, n: Node<'_>) -> bool {
        !self.nonnull(n)
            && n.children_by_field_name("declarator", &mut n.walk())
                .any(|v| {
                    v.child_by_field_name("value").is_none_or(|init| {
                        init.kind() == "null_literal"
                            || !modifier(n, "final")
                            || !(init.kind().ends_with("_literal")
                                || matches!(
                                    init.kind(),
                                    "object_creation_expression"
                                        | "array_creation_expression"
                                        | "true"
                                        | "false"
                                ))
                    })
                })
    }

    fn field_declaration(
        &mut self,
        n: Node<'_>,
        property: Option<&Property>,
        companion: bool,
    ) -> Result<()> {
        let ty = field(n, "type")?;
        let raw = self.text(ty);
        for var in n.children_by_field_name("declarator", &mut n.walk()) {
            let name = identifier(self.name(var)?);
            let init = var.child_by_field_name("value");
            let immutable = modifier(n, "final") || n.kind() == "constant_declaration";
            let kind = if immutable || matches!(property, Some(Property::ReadOnly)) {
                "val"
            } else {
                "var"
            };
            let access = if property.is_some() {
                ""
            } else {
                visibility(n)
            };
            let literal = init.is_some_and(|v| {
                v.kind().ends_with("_literal") || matches!(v.kind(), "true" | "false")
            });
            let constant = (companion || modifier(n, "static"))
                && immutable
                && literal
                && init.is_some_and(|n| n.kind() != "null_literal")
                && (types::primitive(raw) || raw == "String");
            let kotlin = self.ty(ty, self.field_nullable(n))?;
            let suffix = if let Some(v) = init {
                format!(" = {}", self.initializer(v, ty)?)
            } else if !immutable {
                format!(" = {}", types::default_value(raw))
            } else {
                String::new()
            };
            self.annotations(n)?;
            if modifier(n, "transient") {
                self.line("@Transient")
            }
            if modifier(n, "volatile") {
                self.line("@Volatile")
            }
            let prefix = if constant {
                "const "
            } else {
                if (matches!(property, Some(Property::Plain)) && self.fix)
                    || (property.is_none() && access != "private ")
                {
                    self.line("@JvmField")
                }
                ""
            };
            let infer_default = property.is_none()
                && access == "private "
                && !immutable
                && init.is_none()
                && matches!(
                    raw,
                    "int" | "boolean" | "long" | "double" | "float" | "char"
                );
            let hint = if infer_default {
                String::new()
            } else {
                format!(": {kotlin}")
            };
            self.line(format!("{access}{prefix}{kind} {name}{hint}{suffix}"));
            match property {
                Some(Property::PrivateSet) => self.line("    private set"),
                Some(Property::Bounded { name, rhs }) => {
                    self.line(format!("    set({name}) {{"));
                    self.line(format!("        field = {rhs}"));
                    self.line("    }");
                }
                _ => {}
            }
        }
        Ok(())
    }
}
