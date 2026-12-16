//! Property declarations and primary constructors share one plan so that
//! the caller rewrite sees the same JVM surface as the Kotlin emitter.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) enum Property {
    Plain,
    ReadOnly,
    PrivateSet,
    Bounded { name: String, rhs: String },
}
#[derive(Default)]
pub(super) struct Properties {
    pub skip: BTreeSet<usize>,
    pub fields: BTreeMap<usize, Property>,
    pub constructor: String,
}
impl Writer<'_> {
    fn accessor(
        &mut self,
        result: &mut Properties,
        method: Node<'_>,
        name: &str,
        setter: bool,
        jvm_field: bool,
    ) -> Result<()> {
        result.skip.insert(method.start_byte());
        self.output.properties.push(Accessor {
            offset: field(method, "name")?.start_byte() as u32,
            field: name.to_owned(),
            setter,
            jvm_field,
        });
        Ok(())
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
            self.budget.check()?;
            let find = |prefix: &str| {
                let method_name = format!("{prefix}{suffix}");
                members.iter().copied().find(|n| {
                    n.kind() == "method_declaration"
                        && self.name(*n).is_ok_and(|s| s == method_name)
                })
            };
            let Some(getter) = find("get").filter(|&m| self.getter(m, name, raw_ty)) else {
                continue;
            };
            // JVM names of isX properties don't have a get prefix.
            if name
                .strip_prefix("is")
                .is_some_and(|rest| rest.starts_with(char::is_uppercase))
                || modifier(field_node, "volatile")
            {
                continue;
            }
            let setter = find("set");
            if self.virtual_method(getter) || setter.is_some_and(|m| self.virtual_method(m)) {
                continue;
            }
            let prop = match setter {
                Some(method) if mutable => {
                    let Some((param, rhs)) = self.setter(method, name, raw_ty) else {
                        continue;
                    };
                    if self.text(rhs) == param {
                        Property::Plain
                    } else {
                        let Some((op, args)) = self.bounded_value(rhs, param, raw_ty) else {
                            continue;
                        };
                        if self.field_written(body, name, Some(method.start_byte()))? {
                            continue;
                        }
                        let path = format!("kotlin.math.{op}");
                        let name_conflict =
                            members.iter().any(|m| self.name(*m).is_ok_and(|s| s == op))
                                || self.layout.has_imports
                                || param == op
                                || name == op;
                        let callee = if name_conflict {
                            path
                        } else {
                            self.imports.insert(path);
                            op
                        };
                        Property::Bounded {
                            name: identifier(param),
                            rhs: format!("{callee}{args}"),
                        }
                    }
                }
                Some(_) => continue,
                None if !mutable => Property::Plain,
                None if self.field_written(body, name, None)? => Property::PrivateSet,
                None => Property::ReadOnly,
            };
            let jvm_field = matches!(prop, Property::Plain) && self.fix;
            self.accessor(&mut result, getter, name, false, jvm_field)?;
            if let Some(method) = setter {
                self.accessor(&mut result, method, name, true, jvm_field)?;
            }
            result.fields.insert(field_node.start_byte(), prop);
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
