//! Source positions are validated when creating a line breakpoint. The VM
//! line table determines which compiled instruction(s) receive it at runtime.
use super::model::Site;
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project, slash};
use rivo_syntax::{Lang, syntax_tree};

pub(crate) fn uri(p: &Project, relative: &str) -> Result<String> {
    url::Url::from_file_path(p.root().join(p.relative(relative)?))
        .map(|url| url.to_string())
        .map_err(|_| anyhow::anyhow!("Invalid source path"))
}

pub(crate) fn line_site(
    p: &Project,
    path: &str,
    line: u32,
    budget: &Budget,
) -> Result<(Site, String)> {
    let path = slash(&p.resolve_uri(path)?);
    let text = p
        .text(&path)
        .with_context(|| format!("File not found: {path}"))?;
    let lang = Lang::for_path(&path).context("A JVM source file is required")?;
    let at = line.saturating_sub(1) as usize;
    let code = text.lines().nth(at).unwrap_or("").trim();
    let invalid =
        || format!("Cannot set breakpoint at {path}:{line} (not an executable location).");
    ensure!(line > 0 && !code.is_empty(), "{}", invalid());
    let tree = syntax_tree(lang, &text, budget)?;
    let mut stack = vec![tree.root_node()];
    let mut executable = false;
    while let Some(node) = stack.pop() {
        if node.start_position().row > at || node.end_position().row < at {
            continue;
        }
        if node.start_position().row == at
            && matches!(
                node.kind(),
                "local_variable_declaration"
                    | "expression_statement"
                    | "return_statement"
                    | "throw_statement"
                    | "assert_statement"
                    | "if_statement"
                    | "for_statement"
                    | "enhanced_for_statement"
                    | "while_statement"
                    | "do_statement"
                    | "break_statement"
                    | "continue_statement"
                    | "yield_statement"
                    | "synchronized_statement"
                    | "try_with_resources_statement"
                    | "switch_expression"
                    | "method_invocation"
                    | "assignment_expression"
                    | "object_creation_expression"
                    | "lambda_expression"
                    | "constructor_invocation"
                    | "explicit_constructor_invocation"
                    | "call_expression"
                    | "property_declaration"
                    | "return_expression"
                    | "throw_expression"
                    | "if_expression"
                    | "when_expression"
                    | "assignment"
                    | "function_body"
                    | "update_expression"
            )
        {
            executable = true;
            break;
        }
        if node.kind() == "variable_declarator"
            && node.start_position().row == at
            && node.child_by_field_name("value").is_some()
        {
            executable = true;
            break;
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    ensure!(executable, "{}", invalid());
    let uri = uri(p, &path)?;
    Ok((
        Site::Line {
            path,
            uri,
            line,
            kotlin: lang == Lang::Kotlin,
        },
        code.to_owned(),
    ))
}
