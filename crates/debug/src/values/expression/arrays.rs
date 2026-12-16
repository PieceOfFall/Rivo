//! Bounded Java array construction, including partial dimensions, nested
//! initializers and shallow copies. Validate the rectangular shape up front.
use super::{Eval, part};
use crate::values::arithmetic;
use anyhow::{Context, Result, ensure};
use rivo_jdwp::Value;
use tree_sitter::Node;

impl Eval<'_> {
    pub(super) fn new_array(&mut self, node: Node<'_>, depth: usize) -> Result<Value> {
        ensure!(
            self.invoke && self.locals.is_none(),
            "Array construction requires explicit expression evaluation"
        );
        let ty = self.descriptor(part(node, "type")?)?;
        let mut c = node.walk();
        let mut dimensions = vec![];
        let mut rank = 0;
        for dim in node.children_by_field_name("dimensions", &mut c) {
            if dim.kind() == "dimensions_expr" {
                let n = dim.named_child(0).context("Missing array length")?;
                let value = self.eval(n, depth)?;
                ensure!(
                    !matches!(value, Value::Long(_)),
                    "Array length must be an int"
                );
                let size = usize::try_from(arithmetic::integer(value)?)
                    .context("Negative array length")?;
                ensure!(size <= 65536, "Debugger array exceeds 65536 elements");
                dimensions.push(size);
                rank += 1;
            } else {
                rank += self.text(dim).matches('[').count();
            }
            ensure!(rank <= 16, "Too many array dimensions");
        }
        ensure!(rank > 0 && depth + rank <= 32, "Invalid array rank");
        let descriptor = "[".repeat(rank) + &ty;
        if let Some(node) = node.child_by_field_name("value") {
            ensure!(
                dimensions.is_empty(),
                "Cannot mix array lengths and initializers"
            );
            self.initialized(&descriptor, node, depth)
        } else {
            let (mut arrays, mut total, mut slots) = (0usize, 0usize, 1usize);
            for &n in &dimensions {
                arrays += slots;
                slots = slots.saturating_mul(n);
                total = total.saturating_add(slots);
                ensure!(
                    total <= self.array_budget && arrays <= self.left,
                    "Array creation exceeds the debugger evaluation budget"
                );
            }
            self.rectangular(&descriptor, &dimensions)
        }
    }

    fn allocate(&mut self, ty: &str, length: usize) -> Result<Value> {
        ensure!(
            self.left > 0 && length <= self.array_budget,
            "Array creation exceeds the debugger evaluation budget"
        );
        self.left -= 1;
        self.array_budget -= length;
        let class = self.prepare(ty)?;
        self.vm.wire.new_array(class, length as u32)
    }

    fn rectangular(&mut self, ty: &str, dims: &[usize]) -> Result<Value> {
        let (&length, inner) = dims.split_first().context("Missing array length")?;
        let array = self.allocate(ty, length)?;
        if !inner.is_empty() {
            let children = (0..length)
                .map(|_| self.rectangular(&ty[1..], inner))
                .collect::<Result<Vec<_>>>()?;
            self.vm
                .wire
                .set_array_range(array.object().context("Missing array")?, 0, &children)?;
        }
        Ok(array)
    }

    fn initialized(&mut self, ty: &str, init: Node<'_>, depth: usize) -> Result<Value> {
        let elem = ty
            .strip_prefix('[')
            .context("Unexpected nested array initializer")?;
        let mut cursor = init.walk();
        let nodes = init
            .named_children(&mut cursor)
            .filter(|n| !n.is_extra())
            .collect::<Vec<_>>();
        ensure!(
            nodes.len() <= self.left && depth <= 32,
            "Too many array initializers"
        );
        let array = self.allocate(ty, nodes.len())?;
        let mut values = Vec::with_capacity(nodes.len());
        for item in nodes {
            let value = if item.kind() == "array_initializer" {
                self.initialized(elem, item, depth + 1)?
            } else {
                self.eval(item, depth + 1)?
            };
            values.push(self.vm.checked_value(value, elem)?);
        }
        self.vm
            .wire
            .set_array_range(array.object().context("Missing array")?, 0, &values)?;
        Ok(array)
    }

    pub(super) fn clone_array(&mut self, id: u64, class: u64) -> Result<Value> {
        let length = self.vm.wire.array_length(id)?;
        let ty = self.vm.wire.signature(class)?;
        let array = self.allocate(&ty, length as usize)?;
        let values = self.vm.wire.array_values(id, 0, length)?;
        self.vm
            .wire
            .set_array_range(array.object().context("Missing array")?, 0, &values)?;
        Ok(array)
    }
}
