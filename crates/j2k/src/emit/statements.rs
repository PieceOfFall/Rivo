use super::*;

impl Writer<'_> {
    fn contents(&mut self, body: Node<'_>) -> Result<()> {
        if body.kind() == "block" {
            for item in named(body) {
                self.statement(item)?
            }
        } else {
            self.statement(body)?
        }
        Ok(())
    }
    pub(super) fn braced(&mut self, prefix: &str, body: Node<'_>) -> Result<()> {
        self.line(format!("{prefix} {{"));
        self.depth += 1;
        self.contents(body)?;
        self.depth -= 1;
        self.line("}");
        Ok(())
    }

    // Keep single Java statements on one line. Never flatten an explicit
    // block or an inner if, which could make an else bind to another branch.
    fn simple_statement(&self, n: Node<'_>) -> Result<Option<String>> {
        Ok(Some(match n.kind() {
            "expression_statement" => self.expr(first(n)?)?,
            "throw_statement" => format!("throw {}", self.expr(first(n)?)?),
            "return_statement" => {
                if let Some(v) = n.named_child(0) {
                    format!("return {}", self.expr(v)?)
                } else {
                    "return".into()
                }
            }
            "break_statement" | "continue_statement" if n.named_child_count() == 0 => {
                n.kind().trim_end_matches("_statement").to_owned()
            }
            _ => return Ok(None),
        }))
    }
    pub(super) fn statement(&mut self, n: Node<'_>) -> Result<()> {
        if let Some(line) = self.simple_statement(n)? {
            self.line(line);
            return Ok(());
        }
        self.budget.check()?;
        match n.kind() {
            "line_comment" | "block_comment" => self.line(self.text(n)),
            "local_variable_declaration" => self.local(n)?,
            "if_statement" => {
                let cond = self.expr(field(n, "condition")?)?;
                let alternative = n.child_by_field_name("alternative");
                if let Some(yes) = self.simple_statement(field(n, "consequence")?)? {
                    if let Some(other) = alternative {
                        if let Some(no) = self.simple_statement(other)? {
                            self.line(format!("if {cond} {yes} else {no}"));
                            return Ok(());
                        }
                    } else {
                        self.line(format!("if {cond} {yes}"));
                        return Ok(());
                    }
                }
                self.line(format!("if {cond} {{"));
                self.depth += 1;
                self.contents(field(n, "consequence")?)?;
                self.depth -= 1;
                if let Some(other) = n.child_by_field_name("alternative") {
                    self.line("} else {");
                    self.depth += 1;
                    self.contents(other)?;
                    self.depth -= 1;
                }
                self.line("}");
            }
            "while_statement" => {
                let cond = self.expr(field(n, "condition")?)?;
                self.braced(&format!("while {cond}"), field(n, "body")?)?;
            }
            "do_statement" => {
                self.line("do {");
                self.depth += 1;
                self.contents(field(n, "body")?)?;
                self.depth -= 1;
                self.line(format!("}} while {}", self.expr(field(n, "condition")?)?));
            }
            "enhanced_for_statement" => {
                let source = self.deref(field(n, "value")?)?;
                let header = format!("for ({} in {source})", identifier(self.name(n)?));
                let body = field(n, "body")?;
                if let Some(line) = self.simple_statement(body)? {
                    self.line(format!("{header} {line}"));
                } else {
                    self.braced(&header, body)?;
                }
            }
            "for_statement" => self.counted_loop(n)?,
            "block" => self.braced("run", n)?,
            "synchronized_statement" => self.braced(
                &format!("synchronized{}", self.expr(first(n)?)?),
                field(n, "body")?,
            )?,
            "try_statement" => self.try_block(n)?,
            _ => return unsupported(n),
        }
        Ok(())
    }

    fn local(&mut self, n: Node<'_>) -> Result<()> {
        let ty = field(n, "type")?;
        for var in n.children_by_field_name("declarator", &mut n.walk()) {
            let name = self.name(var)?;
            let value = var.child_by_field_name("value");
            let mutable = n.parent().is_some_and(|parent| self.assigned(parent, name));
            let kind = if mutable { "var" } else { "val" };
            let nullable =
                value.is_some_and(|v| v.kind() == "null_literal") || (mutable && !self.nonnull(n));
            let exact = value.is_some_and(|v| match (self.text(ty), v.kind()) {
                ("int", "decimal_integer_literal") => !self.text(v).ends_with(['l', 'L']),
                ("long", "decimal_integer_literal") => self.text(v).ends_with(['l', 'L']),
                ("boolean", "true" | "false") | ("char", "character_literal") => true,
                ("String" | "java.lang.String", "string_literal") => !mutable,
                _ => false,
            });
            let hint = if self.text(ty) == "var" || exact {
                String::new()
            } else {
                format!(": {}", self.ty(ty, nullable)?)
            };
            let init = if let Some(v) = value {
                format!(" = {}", self.initializer(v, ty)?)
            } else {
                String::new()
            };
            self.line(format!("{kind} {}{hint}{init}", identifier(name)));
        }
        Ok(())
    }
}

impl Writer<'_> {
    fn counted_loop(&mut self, n: Node<'_>) -> Result<()> {
        let init = field(n, "init")?;
        let condition = field(n, "condition")?;
        let update = field(n, "update")?;
        let body = field(n, "body")?;
        if init.kind() != "local_variable_declaration"
            || condition.kind() != "binary_expression"
            || update.kind() != "update_expression"
            || n.children_by_field_name("update", &mut n.walk()).count() != 1
            || init
                .children_by_field_name("declarator", &mut init.walk())
                .count()
                != 1
        {
            return unsupported(n);
        }
        let var = field(init, "declarator")?;
        let name = self.name(var)?;
        let right = field(condition, "right")?;
        let op = self.text(field(condition, "operator")?);
        let increment = self.text(update).contains("++");
        if self.text(field(condition, "left")?) != name
            || self.text(first(update)?) != name
            || !matches!(
                right.kind(),
                "identifier" | "decimal_integer_literal" | "field_access"
            )
            || self.assigned(body, name)
            || self.assigned(body, self.text(right))
        {
            return unsupported(n);
        }
        let range = match (op, increment) {
            ("<", true) => "until",
            ("<=", true) => "..",
            (">=", false) => "downTo",
            _ => return unsupported(n),
        };
        let start = self.expr(field(var, "value")?)?;
        let end = self.expr(right)?;
        self.braced(
            &format!("for ({} in {start} {range} {end})", identifier(name)),
            body,
        )
    }

    fn try_block(&mut self, n: Node<'_>) -> Result<()> {
        self.line("try {");
        self.depth += 1;
        self.contents(field(n, "body")?)?;
        self.depth -= 1;
        for part in named(n) {
            let block = match part.kind() {
                "catch_clause" => {
                    let param = first(part)?;
                    let name = identifier(self.name(param)?);
                    let ty = child(param, "catch_type").context("Missing catch type")?;
                    if ty.named_child_count() != 1 {
                        return unsupported(ty);
                    }
                    self.line(format!(
                        "}} catch ({name}: {}) {{",
                        self.ty(first(ty)?, false)?
                    ));
                    field(part, "body")?
                }
                "finally_clause" => {
                    self.line("} finally {");
                    first(part)?
                }
                _ => continue,
            };
            self.depth += 1;
            self.contents(block)?;
            self.depth -= 1;
        }
        self.line("}");
        Ok(())
    }
}
