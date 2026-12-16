//! Collapse only direct JavaBean accessors and constructors which do
//! nothing other than assign matching parameters to their backing fields.
use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Properties {
    pub skip: BTreeSet<usize>,
    pub fields: BTreeSet<usize>,
    pub constructor: String,
}

impl Writer<'_> {
    fn backing_field(&self, node: Node<'_>, name: &str) -> bool {
        match node.kind() {
            "identifier" => self.text(node) == name,
            "field_access" => {
                node.child_by_field_name("object")
                    .is_some_and(|t| t.kind() == "this")
                    && node
                        .child_by_field_name("field")
                        .is_some_and(|n| self.text(n) == name)
            }
            _ => false,
        }
    }
    fn direct_accessor(&self, method: Node<'_>, name: &str, raw_ty: &str, setter: bool) -> bool {
        if !modifier(method, "public")
            || modifier(method, "static")
            || modifier(method, "synchronized")
            || child(method, "modifiers").is_some_and(|n| n.named_child_count() != 0)
        {
            return false;
        }
        let Some(body) = method.child_by_field_name("body") else {
            return false;
        };
        let Some(params) = method.child_by_field_name("parameters") else {
            return false;
        };
        let Some(ty) = method.child_by_field_name("type") else {
            return false;
        };
        if body.named_child_count() != 1 {
            return false;
        }
        let item = body.named_child(0).unwrap();
        let Some(value) = item.named_child(0) else {
            return false;
        };
        if setter {
            if self.text(ty) != "void"
                || params.named_child_count() != 1
                || value.kind() != "assignment_expression"
            {
                return false;
            }
            let param = params.named_child(0).unwrap();
            param
                .child_by_field_name("type")
                .is_some_and(|t| self.text(t) == raw_ty)
                && value
                    .child_by_field_name("operator")
                    .is_some_and(|op| op.kind() == "=")
                && value
                    .child_by_field_name("left")
                    .is_some_and(|left| self.backing_field(left, name))
                && value
                    .child_by_field_name("right")
                    .is_some_and(|right| self.name(param).is_ok_and(|s| s == self.text(right)))
        } else {
            self.text(ty) == raw_ty
                && params.named_child_count() == 0
                && item.kind() == "return_statement"
                && self.backing_field(value, name)
        }
    }

    pub(super) fn properties(&mut self, body: Node<'_>) -> Result<Properties> {
        let mut result = Properties::default();
        let members = named(body);
        let mut props = Vec::new();
        for field_node in members.iter().copied().filter(|n| {
            n.kind() == "field_declaration"
                && modifier(*n, "private")
                && !modifier(*n, "static")
                && child(*n, "modifiers").is_none_or(|m| m.named_child_count() == 0)
        }) {
            let vars = field_node
                .children_by_field_name("declarator", &mut field_node.walk())
                .collect::<Vec<_>>();
            let [var] = vars.as_slice() else { continue };
            let name = self.name(*var)?;
            let Some(c) = name.chars().next() else {
                continue;
            };
            let suffix = format!("{}{}", c.to_uppercase(), &name[c.len_utf8()..]);
            let raw_ty = self.text(field(field_node, "type")?);
            let mutable = !modifier(field_node, "final");
            let mut methods = Vec::new();
            for (keyword, setter) in [("get", false), ("set", true)] {
                let method_name = format!("{keyword}{suffix}");
                if let Some(&method) = members.iter().find(|n| {
                    n.kind() == "method_declaration"
                        && self.name(**n).is_ok_and(|s| s == method_name)
                        && self.direct_accessor(**n, name, raw_ty, setter)
                }) {
                    methods.push((method, setter));
                }
            }
            if methods.len() != 1 + usize::from(mutable) || methods[0].1 {
                continue;
            }
            for (method, setter) in methods {
                result.skip.insert(method.start_byte());
                self.output.properties.push(Accessor {
                    offset: field(method, "name")?.start_byte() as u32,
                    field: name.to_owned(),
                    setter,
                });
            }
            result.fields.insert(field_node.start_byte());
            if !mutable && var.child_by_field_name("value").is_none() {
                props.push((field_node, name, raw_ty));
            }
        }
        if props.is_empty() {
            return Ok(result);
        }
        let constructors = members
            .into_iter()
            .filter(|n| n.kind() == "constructor_declaration")
            .collect::<Vec<_>>();
        let [ctor] = constructors.as_slice() else {
            return Ok(result);
        };
        if !modifier(*ctor, "public") || child(*ctor, "throws").is_some() {
            return Ok(result);
        }
        let params = named(field(*ctor, "parameters")?);
        let statements = named(field(*ctor, "body")?);
        if params.len() != statements.len() || params.len() != props.len() {
            return Ok(result);
        }
        let mut primary = Vec::new();
        for (param, stmt) in params.iter().zip(&statements) {
            if param.kind() != "formal_parameter" || stmt.kind() != "expression_statement" {
                return Ok(result);
            }
            let name = self.name(*param)?;
            let Some(&(_, _, raw_ty)) = props.iter().find(|(_, n, _)| *n == name) else {
                return Ok(result);
            };
            let assign = first(*stmt)?;
            if assign.kind() != "assignment_expression"
                || field(assign, "operator")?.kind() != "="
                || field(assign, "left")?.kind() != "field_access"
                || !self.backing_field(field(assign, "left")?, name)
                || self.text(field(assign, "right")?) != name
                || self.text(field(*param, "type")?) != raw_ty
            {
                return Ok(result);
            }
            let annotation = if self.fix { "@JvmField " } else { "" };
            let ty = self.ty(field(*param, "type")?, !self.nonnull(*param))?;
            primary.push(format!("{annotation}val {}: {ty}", identifier(name)));
        }
        result.constructor = format!("({})", primary.join(", "));
        result.skip.insert(ctor.start_byte());
        result.skip.extend(props.iter().map(|p| p.0.start_byte()));
        Ok(result)
    }
}
