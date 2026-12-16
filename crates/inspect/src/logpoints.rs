//! Java console writes eligible for the debugger's logpoint suggestion.
use crate::{Collector, Severity};
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

impl Collector<'_> {
    pub(super) fn logpoint(
        &mut self,
        resolver: &mut Resolver<'_>,
        file: u32,
        node: Node<'_>,
        text: &str,
    ) -> Result<()> {
        let Some(name) = node.child_by_field_name("name") else {
            return Ok(());
        };
        let raw = |n: Node<'_>| &text[n.byte_range()];
        if raw(name) != "println"
            || node
                .parent()
                .is_none_or(|p| p.kind() != "expression_statement")
            || node
                .child_by_field_name("arguments")
                .is_none_or(|a| a.named_child_count() != 1)
        {
            return Ok(());
        }
        let Some(stream) = node
            .child_by_field_name("object")
            .filter(|n| n.kind() == "field_access")
        else {
            return Ok(());
        };
        if !stream
            .child_by_field_name("field")
            .is_some_and(|f| raw(f) == "out")
        {
            return Ok(());
        }
        let Some(class) = stream.child_by_field_name("object") else {
            return Ok(());
        };
        let db = resolver.db;
        match raw(class) {
            "java.lang.System" => {}
            "System" => {
                if db
                    .reference_at(file, class.start_byte() as u32)
                    .and_then(|id| resolver.definition(id))
                    .is_some()
                    || !db
                        .types_named(
                            format!("{}.System", db.unit(file).package).trim_start_matches('.'),
                        )
                        .is_empty()
                    || db
                        .unit(file)
                        .imports
                        .iter()
                        .any(|i| i.path.ends_with(".System") && i.path != "java.lang.System")
                {
                    return Ok(());
                }
            }
            _ => return Ok(()),
        }
        // A logpoint is associated with the whole executable source line.
        let at = self.lines.position(name.start_byte())?;
        let beginning = node
            .start_byte()
            .saturating_sub(node.start_position().column);
        if !text[beginning..node.start_byte()].trim().is_empty() {
            return Ok(());
        }
        self.add(
            at,
            Severity::DebuggerSuggestion,
            Some("JavaPrintToLogpoint"),
            "'System.out.println()' call can be replaced with a logpoint".to_owned(),
        );
        Ok(())
    }
}
