//! Java assignable expressions. Resolve a receiver or subscript once, before
//! evaluating the right hand side. Only explicit evaluation can mutate the VM.
use super::{Eval, part};
use crate::values::{Binding, WriteTarget, arithmetic};
use anyhow::{Context, Result, bail, ensure};
use rivo_jdwp::Value;
use tree_sitter::Node;

impl Eval<'_> {
    pub(super) fn place(&mut self, node: Node<'_>, depth: usize) -> Result<Binding> {
        ensure!(
            depth <= 32 && self.left > 0,
            "Expression exceeds the debugger evaluation budget"
        );
        self.left -= 1;
        let next = depth + 1;
        match node.kind() {
            "identifier" | "this" => {
                let name = self.text(node);
                if let Some(locals) = self.locals {
                    return locals
                        .iter()
                        .find(|b| b.name == name)
                        .cloned()
                        .context("Not a visible variable");
                }
                let frame = self.vm.frame(self.thread, self.index)?;
                self.vm.root_binding(self.thread, frame, name)
            }
            "parenthesized_expression" => {
                self.place(node.named_child(0).context("Empty parentheses")?, next)
            }
            "field_access" => {
                let obj = part(node, "object")?;
                let field = self.text(part(node, "field")?);
                match self.eval(obj, next) {
                    Ok(value) => self.vm.property(value, field),
                    Err(err) if self.locals.is_some() => Err(err),
                    Err(original) => {
                        let class = self
                            .vm
                            .resolve_class(self.text(obj), self.class)
                            .map_err(|_| original)?;
                        self.vm
                            .field_binding(None, class, field)?
                            .context("Static field was not found")
                    }
                }
            }
            "array_access" => {
                let array = self.eval(part(node, "array")?, next)?;
                let subscript = arithmetic::integer(self.eval(part(node, "index")?, next)?)?;
                let index = u32::try_from(subscript).map_err(|_| {
                    anyhow::anyhow!(
                        "java.lang.IndexOutOfBoundsException : Invalid array index: {subscript}"
                    )
                })?;
                ensure!(
                    !matches!(array, Value::Object { id: 0, .. }),
                    "java.lang.NullPointerException"
                );
                self.vm
                    .element(array.object().context("Expected an array")?, index)
            }
            _ => bail!("Expression does not designate a variable"),
        }
    }

    pub(super) fn update(&mut self, node: Node<'_>, depth: usize) -> Result<Value> {
        ensure!(
            self.invoke && self.locals.is_none(),
            "Assignments require explicit expression evaluation"
        );
        let increment = node.kind() == "update_expression";
        let left = if increment {
            node.named_child(0).context("Missing operand")?
        } else {
            part(node, "left")?
        };
        let binding = self.place(left, depth)?;
        ensure!(
            !matches!(binding.target, WriteTarget::Immutable),
            "Cannot modify this value"
        );
        let old = binding.value;
        let postfix = increment && node.start_byte() == left.start_byte();
        let changed = if increment {
            let op = if self.text(node).contains("++") {
                "+"
            } else {
                "-"
            };
            arithmetic::binary(old, op, Value::Int(1))?
        } else {
            let op = self.text(part(node, "operator")?);
            let right = self.eval(part(node, "right")?, depth)?;
            if op == "=" {
                right
            } else if op == "+=" && binding.signature == "Ljava/lang/String;" {
                let joined = self.plain(old)? + &self.plain(right)?;
                self.vm.wire.create_string(&joined)?
            } else {
                arithmetic::binary(
                    old,
                    op.strip_suffix('=')
                        .context("Invalid assignment operator")?,
                    right,
                )?
            }
        };
        let value = if increment || self.text(part(node, "operator")?) != "=" {
            arithmetic::compound(changed, &binding.signature)?
        } else {
            self.vm.checked_value(changed, &binding.signature)?
        };
        self.vm
            .write_target(self.thread, self.index, binding.target, value)?;
        Ok(if postfix { old } else { value })
    }
}
