use super::{Call, DOT, NON_REGEX, unparen};
use crate::Collector;
use anyhow::Result;
use rivo_java::annotations::literal;
use std::borrow::Cow;
use tree_sitter::Node;

impl<'tree, 's> Call<'_, '_, 'tree, 's> {
    fn constant(&mut self, mut n: Node<'tree>) -> Option<Cow<'s, str>> {
        // Never infer a pattern from the spelling of a variable or the
        // current value of a mutable binding. Follow final constants locally.
        for _ in 0..8 {
            n = unparen(n);
            if n.kind() == "string_literal" {
                return (n.byte_range().len() <= 8192).then(|| literal(self.raw(n)))?;
            }
            if n.kind() != "identifier" {
                return None;
            }
            let site = self.r.db.reference_at(self.file, n.start_byte() as u32)?;
            let d = self.r.definition(site)?;
            let s = self.r.db.symbol(d.symbol);
            if d.symbol.file != self.file || d.parameter.is_some() || !s.has_flag("final") {
                return None;
            }
            let at = s.at.range();
            let enclosing = std::iter::successors(n.parent(), |p| p.parent())
                .take(128)
                .find(|p| p.byte_range().contains(&at.start))?;
            let id = enclosing.descendant_for_byte_range(at.start, at.end)?;
            n = id
                .parent()
                .filter(|p| p.kind() == "variable_declarator")?
                .child_by_field_name("value")?;
        }
        None
    }

    pub(super) fn pattern(
        &mut self,
        out: &mut Collector<'_>,
        arg: Node<'tree>,
        replacement: Option<Node<'tree>>,
    ) -> Result<()> {
        let Some(pattern) = self.constant(arg) else {
            return Ok(());
        };
        let method = self.raw(self.name);
        if pattern == "." {
            return self.report(
                out,
                arg,
                DOT,
                format!("Suspicious regex expression \".\" in call to '{method}()'"),
            );
        }
        // Java Matcher also interprets backslashes and group references in
        // the replacement, independently of the syntax of the pattern.
        if method == "replaceAll"
            && !pattern.contains(['\\', '^', '$', '.', '*', '+', '?', '(', ')', '[', '{', '|'])
            && let Some(value) = replacement.and_then(|n| self.constant(n))
            && !value.contains(['$', '\\'])
        {
            self.report(
                out,
                self.name,
                NON_REGEX,
                "Call to 'replaceAll()' with a non-regex pattern can be replaced with 'replace()'",
            )?;
        }
        Ok(())
    }
}
