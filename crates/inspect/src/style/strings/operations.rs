use super::{Call, EQUALS, SELF, SIMPLIFY, children, sizes, unparen};
use crate::Collector;
use anyhow::Result;
use tree_sitter::Node;

impl<'tree> Call<'_, '_, 'tree, '_> {
    pub(super) fn redundant(&self, out: &mut Collector<'_>) -> Result<()> {
        self.report(
            out,
            self.name,
            SIMPLIFY,
            format!("Call to '{}()' is redundant", self.raw(self.name)),
        )
    }

    // Check the receiver too. substring(1, other.length()) is not equivalent.
    fn own_length(&mut self, arg: Node<'tree>) -> bool {
        let expr = unparen(arg);
        expr.kind() == "method_invocation"
            && expr
                .child_by_field_name("name")
                .is_some_and(|id| self.raw(id) == "length")
            && expr
                .child_by_field_name("arguments")
                .is_some_and(|list| children(list).next().is_none())
            && expr
                .child_by_field_name("object")
                .is_some_and(|base| self.same(base, self.receiver))
    }

    pub(super) fn substring(
        &mut self,
        out: &mut Collector<'_>,
        start: Node<'tree>,
        end: Option<Node<'tree>>,
    ) -> Result<()> {
        let zero = sizes::constant(self.r, self.file, start, self.text) == Some(0);
        let tail = end.is_some_and(|n| self.own_length(n));
        let empty = match end {
            Some(n) => self.same(start, n),
            None => self.own_length(start),
        };
        if zero && (end.is_none() || tail) || end.is_none() && empty {
            self.redundant(out)?;
        } else if let Some(last) = end
            && tail
        {
            self.report(out, last, SIMPLIFY, "Unnecessary string length argument")?;
        }
        if empty
            && let Some(next) = self.node.parent()
            && next.kind() == "method_invocation"
            && next.child_by_field_name("object") == Some(self.node)
            && next
                .child_by_field_name("name")
                .is_some_and(|id| self.raw(id) == "length")
            && next.byte_range().len() <= 1024
        {
            self.report(
                out,
                next,
                "ConstantValue",
                format!("Result of '{}' is always '0'", self.raw(next)),
            )?;
        }
        Ok(())
    }

    pub(super) fn equals(&mut self, out: &mut Collector<'_>, arg: Node<'tree>) -> Result<()> {
        if self.same(self.receiver, arg) {
            self.report(out, self.name, SELF, "'equals()' called on itself")?;
        } else if self.raw(unparen(arg)) == "\"\"" {
            self.report(
                out,
                self.name,
                EQUALS,
                "'equals(\"\")' can be replaced with 'isEmpty()'",
            )?;
        }
        Ok(())
    }
}
