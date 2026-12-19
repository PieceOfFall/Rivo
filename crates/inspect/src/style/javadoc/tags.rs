//! JavaDocParser produces a dedicated snippet element. Declaration checks
//! and file-reference checks traverse different children of a block tag.
use super::{DECLARATION, REFERENCE, warn};
use crate::{Collector, Severity};
use anyhow::Result;
use rivo_syntax::javadoc::{InlineTag, block_tags, inline_tags};
use std::path::Path;
use tree_sitter::Node;

// Language levels from JavadocManagerImpl's standard tag infos.
fn standard(name: &str) -> Option<u16> {
    Some(match name {
        "author" | "deprecated" | "serialData" | "serialField" | "since" | "version"
        | "docRoot" | "noinspection" | "param" | "return" | "serial" | "see" | "link"
        | "exception" | "throws" | "value" => 3,
        "inheritDoc" | "linkplain" => 4,
        "literal" | "code" => 5,
        "apiNote" | "implSpec" | "implNote" => 8,
        "hidden" | "index" | "provides" | "uses" => 9,
        "summary" => 10,
        "systemProperty" => 12,
        "snippet" => 18,
        _ => return None,
    })
}

/// Context constraints in JavadocManagerImpl and its tag info providers.
/// Inline tags are looked up by name but skip isValidInContext.
fn valid_block(name: &str, owner: Node<'_>, text: &str, level: Option<u16>) -> bool {
    let kind = owner.kind();
    let class = matches!(
        kind,
        "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration"
    );
    let field = matches!(
        kind,
        "field_declaration" | "constant_declaration" | "enum_constant"
    );
    let method = matches!(
        kind,
        "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration"
            | "annotation_type_element_declaration"
    );
    match name {
        "author" => method || class || matches!(kind, "package_declaration" | "module_declaration"),
        "version" => class || kind == "package_declaration",
        "param" => method || class && level.is_none_or(|v| v >= 5),
        "return" => {
            method
                && owner
                    .child_by_field_name("type")
                    .is_some_and(|node| &text[node.byte_range()] != "void")
        }
        "throws" | "exception" | "serialData" => method,
        "serial" => class || field,
        "serialField" => field,
        "uses" | "provides" => kind == "module_declaration",
        _ => true,
    }
}

pub(super) struct TagChecks {
    pub level: Option<u16>,
    pub declarations: bool,
    pub references: bool,
}

pub(super) fn check(
    report: &mut Collector<'_>,
    file: &str,
    node: Node<'_>,
    owner: Node<'_>,
    text: &str,
    checks: TagChecks,
) -> Result<()> {
    let TagChecks {
        level,
        declarations,
        references,
    } = checks;
    let base = node.start_byte() + 3;
    let doc = &text[base..node.end_byte() - 2];
    let mut description_end = doc.len();
    if declarations {
        for tag in block_tags(doc) {
            report.budget.check()?;
            let name = tag.name;
            description_end = description_end.min(tag.start);
            if report.profile.javadoc_tags.contains(name) {
                continue;
            }
            let message = match standard(name) {
                Some(since)
                    if level.is_some_and(|v| v < since)
                        || !valid_block(name, owner, text, level) =>
                {
                    format!("Tag '{name}' is not allowed here")
                }
                None => format!("Wrong tag '{name}'"),
                _ => continue,
            };
            warn(report, node, text, base + tag.start, DECLARATION, message)?;
        }
    }
    for tag in inline_tags(doc) {
        report.budget.check()?;
        if tag.name == "snippet" {
            if declarations && tag.start < description_end && level.is_some_and(|v| v < 18) {
                warn(
                    report,
                    node,
                    text,
                    base + tag.start + 1,
                    DECLARATION,
                    "'@snippet' tag is not available at this language level".into(),
                )?;
            }
            if references {
                check_files(report, file, tag, base)?;
            }
        } else if declarations
            && standard(tag.name).is_none()
            && !report.profile.javadoc_tags.contains(tag.name)
        {
            warn(
                report,
                node,
                text,
                base + tag.start + 1,
                DECLARATION,
                format!("Wrong tag '{}'", tag.name),
            )?;
        }
    }
    Ok(())
}

fn trim_prefix(text: &str) -> &str {
    text.trim_start_matches(|c: char| c.is_whitespace() || c == '*')
}

fn check_files(
    report: &mut Collector<'_>,
    file: &str,
    tag: InlineTag<'_>,
    base: usize,
) -> Result<()> {
    let mut rest = trim_prefix(tag.body);
    while !rest.is_empty() && !rest.starts_with(':') {
        report.budget.check()?;
        let key = rest
            .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
            .next()
            .unwrap_or("");
        if key.is_empty() {
            break;
        }
        rest = trim_prefix(&rest[key.len()..]);
        let Some(after) = rest.strip_prefix('=') else {
            continue;
        };
        rest = trim_prefix(after);
        let at = base + tag.value_start() + tag.body.len() - rest.len();
        let value = if let Some(quote @ ('\'' | '"')) = rest.chars().next() {
            let Some((value, tail)) = rest[1..].split_once(quote) else {
                break;
            };
            rest = trim_prefix(tail);
            value
        } else {
            let len = rest
                .find(|ch: char| !ch.is_alphanumeric() && ch != '_' && ch != '$')
                .unwrap_or(rest.len());
            if len == 0 {
                break;
            }
            let value = &rest[..len];
            rest = trim_prefix(&rest[len..]);
            value
        };
        let relative = match key {
            "class" => format!("{}.java", value.replace('.', "/")),
            "file" => value.to_owned(),
            _ => continue,
        };
        if !snippet_file(report, file, &relative, key == "class")? {
            let position = report.lines.position(at)?;
            report.add(
                position,
                Severity::Error,
                Some(REFERENCE),
                format!("Snippet file 'snippet-files/{relative}' is not found"),
            );
        }
    }
    Ok(())
}

fn snippet_file(
    report: &Collector<'_>,
    file: &str,
    relative: &str,
    by_class: bool,
) -> Result<bool> {
    // Interpret segments as children of snippet-files, including on Windows.
    if relative.len() > 4096
        || relative.contains(['\\', ':', '\0'])
        || relative
            .split('/')
            .any(|piece| matches!(piece, "" | "." | ".."))
    {
        return Ok(false);
    }
    let Some(parent) = Path::new(file).parent() else {
        return Ok(false);
    };
    let path = parent.join("snippet-files").join(relative);
    if report.project.require_file(&path).is_ok() {
        return Ok(true);
    }
    if by_class && let Some(dir) = path.parent() {
        // Class references permit a case-insensitive extension, while an
        // explicit file reference uses the file system's name comparison.
        if let Ok(siblings) = report.project.direct_files(dir, report.budget) {
            return Ok(siblings.iter().any(|other| {
                other.file_stem() == path.file_stem()
                    && other
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("java"))
            }));
        }
        report.budget.check()?;
    }
    Ok(false)
}
