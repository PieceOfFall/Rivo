//! Explicit Java type operations. Looking up a type for a cast or a
//! condition must never initialize that type in the target.
use super::{Eval, part};
use crate::{values::arithmetic, vm::type_name};
use anyhow::{Context, Result, ensure};
use rivo_java_se::descriptor;
use rivo_jdwp::{Invocation, Value};
use tree_sitter::Node;

impl Eval<'_> {
    pub(super) fn descriptor(&mut self, node: Node<'_>) -> Result<String> {
        let (node, rank) = if node.kind() == "array_type" {
            let count = self.text(part(node, "dimensions")?).matches('[').count();
            ensure!(count <= 255, "Too many array dimensions");
            (part(node, "element")?, count)
        } else {
            (node, 0)
        };
        let node = if node.kind() == "generic_type" {
            node.named_child(0).context("Missing class name")?
        } else {
            node
        };
        let name = self.text(node);
        let base = if let Some(desc) = descriptor::primitive(name) {
            desc.to_string()
        } else if name == "void" {
            "V".to_string()
        } else {
            ensure!(
                self.locals.is_none(),
                "Automatic expressions cannot look up classes"
            );
            self.vm.resolve_signature(name, self.class)?
        };
        Ok("[".repeat(rank) + &base)
    }

    pub(super) fn cast(&mut self, node: Node<'_>, depth: usize) -> Result<Value> {
        let ty = self.descriptor(part(node, "type")?)?;
        let value = self.eval(part(node, "value")?, depth)?;
        if ty.len() == 1 {
            return arithmetic::compound(value, &ty);
        }
        let actual = self.vm.actual_type(value)?;
        ensure!(
            self.vm.convertible(&actual, &ty)?,
            "Cannot cast '{}' to '{}'",
            type_name(&actual),
            type_name(&ty)
        );
        Ok(value)
    }

    pub(super) fn instance_of(&mut self, node: Node<'_>, depth: usize) -> Result<Value> {
        ensure!(
            node.child_by_field_name("name").is_none(),
            "Pattern variables are not supported"
        );
        let ty = self.descriptor(part(node, "right")?)?;
        let value = self.eval(part(node, "left")?, depth)?;
        ensure!(
            matches!(value, Value::Object { .. }) && ty.len() > 1,
            "Expected reference types"
        );
        let actual = self.vm.actual_type(value)?;
        Ok(Value::Bool(
            !actual.is_empty() && self.vm.convertible(&actual, &ty)?,
        ))
    }

    pub(super) fn class_literal(&mut self, node: Node<'_>) -> Result<Value> {
        ensure!(
            self.locals.is_none(),
            "Automatic expressions cannot look up classes"
        );
        let descriptor = self.descriptor(node.named_child(0).context("Expected a class")?)?;
        if let Some(wrapper) = crate::values::types::wrapper(&descriptor) {
            let ty = self.vm.type_id(wrapper)?;
            return Ok(self
                .vm
                .field_binding(None, ty, "TYPE")?
                .context("No primitive type")?
                .value);
        }
        let ty = self.vm.type_id(&descriptor)?;
        let id = self.vm.wire.class_object(ty)?;
        Ok(Value::Object { tag: b'c', id })
    }

    /// Array classes may not yet exist. Use the defining loader of the
    /// selected frame and do not initialize an array's component class.
    pub(super) fn prepare(&mut self, descriptor: &str) -> Result<u64> {
        ensure!(
            self.invoke && self.locals.is_none(),
            "Allocation requires explicit expression evaluation"
        );
        if let Some(ty) = self.vm.loaded(descriptor)?
            && (ty.type_tag == 3 || ty.prepared())
        {
            return Ok(ty.id);
        }
        let class = self.vm.type_id("Ljava/lang/Class;")?;
        let method = self
            .vm
            .methods(class)?
            .iter()
            .find(|m| {
                m.name == "forName"
                    && m.signature
                        == "(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;"
            })
            .context("Cannot locate Class.forName")?
            .id;
        let array = descriptor.starts_with('[');
        let name = if array {
            descriptor.replace('/', ".")
        } else {
            type_name(descriptor)
        };
        let text = self.vm.wire.create_string(&name)?;
        let loader = self.vm.wire.class_loader(self.class)?;
        self.vm.wire.invoke(
            self.thread,
            None,
            class,
            method,
            &[
                text,
                Value::Bool(!array),
                Value::Object {
                    tag: b'l',
                    id: loader,
                },
            ],
        )?;
        self.vm.type_id(descriptor)
    }

    pub(super) fn construct(&mut self, node: Node<'_>, depth: usize) -> Result<Value> {
        ensure!(
            self.invoke && self.locals.is_none(),
            "Construction requires explicit expression evaluation"
        );
        let mut c = node.walk();
        ensure!(
            !node
                .named_children(&mut c)
                .any(|n| n.kind() == "class_body")
                && self.text(node).starts_with("new"),
            "Anonymous and qualified constructions are not supported"
        );
        let signature = self.descriptor(part(node, "type")?)?;
        let class = self.prepare(&signature)?;
        let args = self.arguments(node, depth)?;
        self.vm
            .call_method(self.thread, Invocation::Constructor, class, "<init>", &args)
    }
}
