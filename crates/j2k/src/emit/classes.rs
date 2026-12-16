use super::{properties::Properties, *};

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
        let mut properties = self.properties(body)?;
        self.annotations(n)?;
        let interface = n.kind() == "interface_declaration";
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
            _ if !modifier(n, "final") => "open class",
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
            if properties.skip.contains(&member.start_byte()) {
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
            let into = if member.kind() == "static_initializer"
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
        let opened =
            !modifier(n, "final") && !interface && !record && n.kind() != "enum_declaration";
        self.members(&normal, &properties, false, opened)?;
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
        for &m in members {
            self.budget.check()?;
            if !previous.is_empty()
                && !matches!(previous, "line_comment" | "block_comment")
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
                "field_declaration" | "constant_declaration" => self.field_declaration(
                    m,
                    properties.fields.contains(&m.start_byte()),
                    companion,
                )?,
                "static_initializer" => self.braced("init", first(m)?)?,
                "block" => self.braced("init", m)?,
                "enum_body_declarations" => {
                    self.members(&named(m), properties, companion, opened)?
                }
                _ if comment(m) => self.line(self.text(m)),
                _ => return unsupported(m),
            }
            previous = m.kind();
        }
        Ok(())
    }

    fn field_declaration(&mut self, n: Node<'_>, property: bool, companion: bool) -> Result<()> {
        let ty = field(n, "type")?;
        let raw = self.text(ty);
        for var in n.children_by_field_name("declarator", &mut n.walk()) {
            let name = identifier(self.name(var)?);
            let init = var.child_by_field_name("value");
            let immutable = modifier(n, "final") || n.kind() == "constant_declaration";
            let kind = if immutable { "val" } else { "var" };
            let access = if property { "" } else { visibility(n) };
            let literal = init.is_some_and(|v| {
                v.kind().ends_with("_literal") || matches!(v.kind(), "true" | "false")
            });
            let constant = companion
                && immutable
                && literal
                && init.is_some_and(|n| n.kind() != "null_literal")
                && (types::primitive(raw) || raw == "String");
            let nullable = !self.nonnull(n)
                && !literal
                && !init.is_some_and(|v| v.kind() == "object_creation_expression");
            let kotlin = self.ty(
                ty,
                nullable || init.is_some_and(|n| n.kind() == "null_literal"),
            )?;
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
                if (property && self.fix) || (!property && access != "private ") {
                    self.line("@JvmField")
                }
                ""
            };
            self.line(format!("{access}{prefix}{kind} {name}: {kotlin}{suffix}"));
        }
        Ok(())
    }
}
