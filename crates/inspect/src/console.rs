//! Java console writes, array overloads and debugger logpoint suggestions.
use crate::{Collector, Severity, flow::children, suppression};
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

// A breakpoint needs an executable location left after removing the
// print. A method may use its closing line, but a branch ending in a
// print cannot move the suggestion outside that branch.
fn eligible(call: Node<'_>) -> bool {
    let Some(mut stmt) = call.parent() else {
        return false;
    };
    if stmt.kind() == "lambda_expression" {
        // Expression lambdas belong to their enclosing call statement.
        // Block lambdas have their own sibling statements.
        for _ in 0..64 {
            let Some(parent) = stmt.parent() else {
                return false;
            };
            stmt = parent;
            if matches!(stmt.kind(), "expression_statement" | "block" | "class_body") {
                break;
            }
        }
    }
    if stmt.kind() != "expression_statement" {
        return false;
    }
    let Some(block) = stmt.parent() else {
        return false;
    };
    if block.kind() == "if_statement" {
        return block.child_by_field_name("consequence") == Some(stmt)
            && block.child_by_field_name("alternative").is_some();
    }
    if !matches!(block.kind(), "block" | "constructor_body") {
        return false;
    }
    let sibling = |next: bool| {
        let mut cursor = stmt;
        for _ in 0..128 {
            let Some(node) = (if next {
                cursor.next_sibling()
            } else {
                cursor.prev_sibling()
            }) else {
                return false;
            };
            if !node.is_extra() {
                return node.is_named() || node.kind() == ";";
            }
            cursor = node;
        }
        false
    };
    sibling(true)
        || (block.parent().is_some_and(|p| {
            matches!(
                p.kind(),
                "method_declaration"
                    | "constructor_declaration"
                    | "compact_constructor_declaration"
            )
        }) && sibling(false))
}

const LOG: &str = "JavaPrintToLogpoint";
const ARRAY: &str = "ImplicitArrayToString";

pub(super) fn enabled(report: &Collector<'_>) -> bool {
    [
        (LOG, Severity::DebuggerSuggestion),
        (ARRAY, Severity::Warning),
    ]
    .into_iter()
    .any(|(id, level)| {
        report
            .profile
            .level(id, level)
            .is_some_and(|s| s >= report.minimum)
    })
}

#[derive(PartialEq, Eq)]
pub(super) enum Stream {
    Out,
    Err,
}

/// The field must resolve to java.lang.System, even when a project
/// defines its own System or a local named System shadows the class.
pub(super) fn stream(r: &mut Resolver<'_>, file: u32, call: Node<'_>) -> Option<Stream> {
    let receiver = call.child_by_field_name("object")?;
    let field = receiver.child_by_field_name("field")?;
    let id = r.db.reference_at(file, field.start_byte() as u32)?;
    let which = match r.db.reference(id).name.as_str() {
        "out" => Stream::Out,
        "err" => Stream::Err,
        _ => return None,
    };
    let (owner, is_static) = r.api_field(id, None)?;
    (owner == "java.lang.System" && is_static).then_some(which)
}

impl Collector<'_> {
    pub(super) fn console(
        &mut self,
        r: &mut Resolver<'_>,
        file: u32,
        node: Node<'_>,
        text: &str,
    ) -> Result<()> {
        let Some(name) = node.child_by_field_name("name") else {
            return Ok(());
        };
        let method = &text[name.byte_range()];
        if !matches!(method, "print" | "println") {
            return Ok(());
        }
        let (Some(stream), Some(arguments)) =
            (stream(r, file, node), node.child_by_field_name("arguments"))
        else {
            return Ok(());
        };
        let mut args = children(arguments);
        let Some(arg) = args.next() else {
            return Ok(());
        };
        if args.next().is_some() {
            return Ok(());
        }
        // PrintStream has an overload for a one-dimensional char[].
        // All other arrays bind to print(Object) and print their identity.
        if arg.byte_range().len() <= 1024
            && let Some(id) = r.db.reference_at(file, name.start_byte() as u32)
            && let [Some(ty)] = r.call_types(id).1.as_slice()
            && ty.ends_with("[]")
            && ty != "char[]"
            && !suppression::java(node, text, arg.start_byte(), ARRAY)
        {
            self.add(
                self.lines.position(arg.start_byte())?,
                Severity::Warning,
                Some(ARRAY),
                format!(
                    "Implicit call to 'toString()' on array '{}'",
                    &text[arg.byte_range()]
                ),
            );
        }
        if stream != Stream::Out
            || method != "println"
            || !eligible(node)
            || suppression::java(node, text, name.start_byte(), LOG)
        {
            return Ok(());
        }
        let at = self.lines.position(name.start_byte())?;
        self.add(
            at,
            Severity::DebuggerSuggestion,
            Some(LOG),
            "'System.out.println()' call can be replaced with a logpoint".to_owned(),
        );
        Ok(())
    }
}
