use super::{classes::visibility, *};

fn annotations(n: Node<'_>) -> Vec<Node<'_>> {
    child(n, "modifiers")
        .map(named)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| matches!(n.kind(), "annotation" | "marker_annotation"))
        .collect()
}

impl Writer<'_> {
    fn annotated(&self, n: Node<'_>, names: &[&str]) -> bool {
        annotations(n).iter().any(|a| {
            self.name(*a)
                .ok()
                .and_then(|s| s.rsplit('.').next())
                .is_some_and(|s| names.contains(&s))
        })
    }
    pub(super) fn nonnull(&self, n: Node<'_>) -> bool {
        self.annotated(n, &["Nonnull", "NotNull", "NonNull"])
    }
    pub(super) fn annotations(&mut self, n: Node<'_>) -> Result<()> {
        for a in annotations(n) {
            let name = self.name(a)?;
            match name.rsplit('.').next().unwrap_or(name) {
                "Override"
                | "Nullable"
                | "NotNull"
                | "Nonnull"
                | "NonNull"
                | "FunctionalInterface" => continue,
                "Deprecated" => self.line("@Deprecated(\"Deprecated in Java\")"),
                "SuppressWarnings" => {
                    let args = field(a, "arguments")?;
                    let mut names = vec![];
                    for item in named(args) {
                        if item.kind() == "element_value_array_initializer" {
                            names.extend(named(item))
                        } else {
                            names.push(item)
                        }
                    }
                    let values = names
                        .iter()
                        .map(|a| self.text(*a))
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.line(format!("@Suppress({values})"))
                }
                _ => {
                    let args = if let Some(args) = a.child_by_field_name("arguments") {
                        self.arguments(args)?
                    } else {
                        String::new()
                    };
                    self.line(format!("@{}{args}", qualified(name)));
                }
            }
        }
        Ok(())
    }
    pub(super) fn assigned(&self, body: Node<'_>, name: &str) -> bool {
        let mut nodes = vec![body];
        while let Some(n) = nodes.pop() {
            let var = match n.kind() {
                "assignment_expression" => n.child_by_field_name("left"),
                "update_expression" => n.named_child(0),
                _ => None,
            };
            if var.is_some_and(|v| v.kind() == "identifier" && self.text(v) == name) {
                return true;
            }
            nodes.extend(named(n));
        }
        false
    }
    fn parameters(&mut self, n: Node<'_>, main: bool) -> Result<(String, Vec<String>)> {
        let mut params = vec![];
        let mut reassigned = vec![];
        let body = n.child_by_field_name("body");
        // A project override shares the local Java declaration's default
        // nullability. @Override by itself is not a non-null contract.
        let external_override = self.annotated(n, &["Override"])
            && !self
                .dispatch
                .get(&n.start_byte())
                .is_some_and(|d| d.overrides)
            && self.name(n)? != "equals";
        for p in named(field(n, "parameters")?) {
            let spread = p.kind() == "spread_parameter";
            let raw_name = if spread {
                self.name(child(p, "variable_declarator").context("Missing vararg parameter")?)?
            } else {
                self.name(p)?
            };
            let name = identifier(raw_name);
            let ty = if spread {
                p.named_children(&mut p.walk())
                    .find(|v| v.kind() != "modifiers")
                    .context("Missing vararg type")?
            } else {
                field(p, "type")?
            };
            ensure!(
                p.child_by_field_name("dimensions").is_none(),
                "Move parameter array brackets next to the type first"
            );
            let assigned = body.is_some_and(|b| self.assigned(b, raw_name));
            let required = !assigned
                && !self.annotated(p, &["Nullable"])
                && !self.virtual_method(n)
                && n.kind() == "method_declaration"
                && body.is_some_and(|b| self.required_at_entry(b, raw_name, self.text(ty)));
            let nullable = !spread
                && !main
                && !self.nonnull(p)
                && !required
                && (!external_override || self.annotated(p, &["Nullable"]));
            let state = if assigned {
                flow::Parameter::Reassigned
            } else if nullable {
                flow::Parameter::Stable
            } else {
                flow::Parameter::Required
            };
            self.parameters.insert(p.start_byte(), state);
            let kotlin = self.ty(ty, nullable)?;
            let prefix = if spread { "vararg " } else { "" };
            params.push(format!("{prefix}{name}: {kotlin}"));
            if assigned {
                reassigned.push(name);
            }
        }
        Ok((params.join(", "), reassigned))
    }

    pub(super) fn method(&mut self, n: Node<'_>, companion: bool, opened: bool) -> Result<()> {
        ensure!(
            !modifier(n, "native"),
            "Native methods require a reviewed JNI signature"
        );
        let constructor = n.kind() == "constructor_declaration";
        let name = self.name(n)?;
        let body = n.child_by_field_name("body");
        let (params, locals) = self.parameters(n, companion && name == "main")?;
        self.annotations(n)?;
        if let Some(throws) = child(n, "throws") {
            let names = named(throws)
                .into_iter()
                .map(|t| Ok(format!("{}::class", self.ty(t, false)?)))
                .collect::<Result<Vec<_>>>()?;
            self.line(format!("@Throws({})", names.join(", ")));
        }
        if companion && !modifier(n, "private") {
            self.line("@JvmStatic")
        }
        if modifier(n, "synchronized") {
            self.line("@Synchronized")
        }
        let mut header = visibility(n).to_owned();
        let mut delegation = None;
        if constructor {
            header.push_str(&format!("constructor({params})"));
            if let Some(call) = body.and_then(|b| child(b, "explicit_constructor_invocation")) {
                header.push_str(&format!(
                    " : {}{}",
                    self.text(field(call, "constructor")?),
                    self.arguments(field(call, "arguments")?)?
                ));
                delegation = Some(call.start_byte());
            } else if n
                .parent()
                .and_then(|p| p.parent())
                .is_some_and(|c| c.child_by_field_name("superclass").is_some())
            {
                header.push_str(" : super()");
            }
        } else {
            let dispatch = self.dispatch.get(&n.start_byte());
            let overrides =
                self.annotated(n, &["Override"]) || dispatch.is_some_and(|d| d.overrides);
            let opened = opened && dispatch.is_none_or(|d| d.open);
            if modifier(n, "abstract") {
                header.push_str("abstract ")
            } else if opened && !modifier(n, "private") && !modifier(n, "final") && !overrides {
                header.push_str("open ")
            }
            if overrides {
                header.push_str("override ")
            }
            let generics = self.params(n)?;
            header.push_str("fun ");
            if !generics.is_empty() {
                header.push_str(&format!("{generics} "))
            }
            header.push_str(&format!("{}({params})", identifier(name)));
            let ty = field(n, "type")?;
            if self.text(ty) != "void" {
                let nullable = self.annotated(n, &["Nullable"])
                    || (body.is_none() && !self.nonnull(n))
                    || body.is_some_and(|b| self.returns_nullable(b));
                header.push_str(&format!(": {}", self.ty(ty, nullable && !self.nonnull(n))?))
            }
        }
        if let Some(b) = body {
            self.line(format!("{header} {{"));
            self.depth += 1;
            for local in locals {
                self.line(format!("var {local} = {local}"))
            }
            for stmt in named(b) {
                if Some(stmt.start_byte()) != delegation {
                    self.statement(stmt)?
                }
            }
            self.depth -= 1;
            self.line("}");
        } else {
            self.line(header)
        }
        Ok(())
    }

    fn returns_nullable(&self, body: Node<'_>) -> bool {
        let mut nodes = vec![body];
        while let Some(n) = nodes.pop() {
            if n.kind() == "return_statement"
                && let Some(result) = n.named_child(0)
            {
                if result.kind() == "null_literal"
                    || result.kind() == "ternary_expression" && self.text(result).contains("null")
                {
                    return true;
                }
                if let Some(decl) = self.declaration(result)
                    && !self.nonnull(decl)
                    && !self.known_nonnull(result, decl)
                    && (decl.kind() == "formal_parameter"
                        || (decl.kind() == "field_declaration" && self.field_nullable(decl)))
                {
                    return true;
                }
            }
            if !matches!(n.kind(), "lambda_expression" | "class_declaration") {
                nodes.extend(named(n))
            }
        }
        false
    }
}
