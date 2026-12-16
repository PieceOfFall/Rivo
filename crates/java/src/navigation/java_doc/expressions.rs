//! Small source-backed facts used by quick documentation. Only a single
//! unconditional return through known String methods licenses a non-null hint.
use super::Doc;
use anyhow::Result;
use rivo_syntax::{Kind, Lang};
use tree_sitter::{Node, Tree};

impl Doc<'_> {
    fn declaration_tree(&self) -> Result<Tree> {
        // Parse in file context so fields, constructors and methods retain
        // their normal node kinds. The tree is dropped before returning.
        rivo_syntax::syntax_tree(Lang::Java, self.text, self.budget)
    }

    fn name_node<'tree>(&self, tree: &'tree Tree) -> Option<Node<'tree>> {
        let span = self.db.symbol(self.id).at;
        tree.root_node()
            .named_descendant_for_byte_range(span.start as usize, span.end as usize)
    }

    pub(super) fn initializer(&self) -> Result<Option<String>> {
        let tree = self.declaration_tree()?;
        let Some(value) = self
            .name_node(&tree)
            .and_then(|n| n.parent())
            .filter(|p| p.kind() == "variable_declarator")
            .and_then(|decl| decl.child_by_field_name("value"))
        else {
            return Ok(None);
        };
        let raw = &self.text[value.byte_range()];
        if raw.len() > 4096 || raw.contains('\n') {
            return Ok(None);
        }
        if value.kind() == "object_creation_expression"
            && let Some(ty) = value.child_by_field_name("type")
        {
            return Ok(Some(format!(
                "{}{}{}",
                &self.text[value.start_byte()..ty.start_byte()],
                self.ty(&self.text[ty.byte_range()]),
                &self.text[ty.end_byte()..value.end_byte()]
            )));
        }
        Ok(Some(raw.to_owned()))
    }

    pub(super) fn non_null_parameter(&self) -> Result<Option<usize>> {
        let sym = self.db.symbol(self.id);
        if sym.kind != Kind::Method
            || !sym.has_flag("private")
            || !sym.annotations.is_empty()
            || self.qualified(self.id, &sym.ty) != "java.lang.String"
        {
            return Ok(None);
        }
        let tree = self.declaration_tree()?;
        let Some(body) = self
            .name_node(&tree)
            .and_then(|node| node.parent())
            .and_then(|node| node.child_by_field_name("body"))
            .filter(|node| node.named_child_count() == 1 && !node.has_error())
        else {
            return Ok(None);
        };
        let Some(mut current) = body
            .named_child(0)
            .filter(|n| n.kind() == "return_statement")
            .and_then(|node| node.named_child(0))
        else {
            return Ok(None);
        };
        let mut calls = 0;
        while current.kind() == "method_invocation" && calls < 32 {
            let (Some(name), Some(receiver), Some(args)) = (
                current.child_by_field_name("name"),
                current.child_by_field_name("object"),
                current.child_by_field_name("arguments"),
            ) else {
                return Ok(None);
            };
            match (&self.text[name.byte_range()], args.named_child_count()) {
                (
                    "trim" | "toString" | "intern" | "strip" | "stripLeading" | "stripTrailing",
                    0,
                )
                | ("toUpperCase" | "toLowerCase", 0 | 1)
                | ("substring", 1 | 2)
                | ("concat" | "repeat", 1)
                | ("replace" | "replaceAll" | "replaceFirst", 2) => {}
                _ => return Ok(None),
            }
            current = receiver;
            calls += 1;
        }
        if calls == 0 || current.kind() != "identifier" {
            return Ok(None);
        }
        let name = &self.text[current.byte_range()];
        Ok(sym.params.iter().position(|p| {
            p.name == name
                && self.qualified(self.id, &p.ty) == "java.lang.String"
                && self
                    .db
                    .unit(self.id.file)
                    .parameter_annotations(p)
                    .is_empty()
        }))
    }
}
