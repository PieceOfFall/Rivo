//! Lightweight Javadoc inspections matching IDEA's `JavadocDeclaration`
//! (`@return` missing description / disallowed on `void` methods) and
//! `JavadocLinkAsPlainText` (bare `http://` / `https://` URLs in Javadoc).
mod tags;
use super::{Checks, warn};
use crate::{Collector, Severity, suppression};
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_java::Resolver;
use rivo_syntax::javadoc::{block_tags, inline_tags, trim_doc_lines};
use tree_sitter::Node;

pub(super) const DECLARATION: &str = "JavadocDeclaration";
pub(super) const PLAIN_LINK: &str = "JavadocLinkAsPlainText";
pub(super) const DANGLING: &str = "DanglingJavadoc";
pub(super) const BLANK_LINES: &str = "JavadocBlankLines";
pub(super) const REFERENCE: &str = "JavadocReference";

pub(super) fn check_comment(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    classpath: &CheckClasspath,
    file: u32,
    node: Node<'_>,
    text: &str,
    checks: &Checks,
) -> Result<()> {
    let raw = &text[node.byte_range()];
    if raw.len() < 5 || !raw.starts_with("/**") || raw.starts_with("/***") || !raw.ends_with("*/") {
        return Ok(());
    }
    let base = node.start_byte();
    let Some(decl) = next_declaration_sibling(node, text).filter(|&n| is_javadoc_owner(n)) else {
        if checks.javadoc_dangling && !is_copyright_header(node, raw) {
            warn(
                report,
                node,
                text,
                base,
                DANGLING,
                "Dangling Javadoc comment".to_owned(),
            )?;
        }
        return Ok(());
    };
    // Tree-sitter stores a comment as a sibling. IDEA attaches it to the
    // declaration, whose annotations suppress its documentation checks.
    let suppressed = |id| suppression::java(decl, text, decl.start_byte(), id);
    let check_decl = checks.javadoc_decl && !suppressed(DECLARATION);
    let check_reference = checks.javadoc_ref && !suppressed(REFERENCE);
    if checks.javadoc_link && !suppressed(PLAIN_LINK) {
        check_plain_links(report, node, text, raw, base)?;
    }
    if checks.javadoc_blank_lines && !suppressed(BLANK_LINES) {
        check_javadoc_blank_lines(report, node, text, raw, base)?;
    }
    if (check_decl || check_reference) && raw.contains('@') {
        tags::check(
            report,
            r.db.path(file),
            node,
            decl,
            text,
            tags::TagChecks {
                level: checks.level,
                declarations: check_decl,
                references: check_reference,
            },
        )?;
    }
    if check_reference {
        let check_dep = report
            .profile
            .level("Deprecation", Severity::Warning)
            .is_some_and(|s| s >= report.minimum);
        check_javadoc_references(
            report,
            r,
            classpath,
            file,
            node,
            Some(decl),
            text,
            raw,
            base,
            check_dep,
        )?;
    }
    if check_decl
        && raw.contains('@')
        && matches!(
            decl.kind(),
            "method_declaration" | "constructor_declaration"
        )
    {
        check_method_tags(report, r, file, node, decl, text)?;
    }
    Ok(())
}

fn is_javadoc_owner(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration"
            | "annotation_type_declaration"
            | "method_declaration"
            | "constructor_declaration"
            | "compact_constructor_declaration"
            | "field_declaration"
            | "constant_declaration"
            | "enum_constant"
            | "annotation_type_element_declaration"
            | "package_declaration"
            | "module_declaration"
    )
}

fn is_copyright_header(node: Node<'_>, raw: &str) -> bool {
    if node.parent().is_none_or(|p| p.kind() != "program") {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    lower.contains("copyright")
        || lower.contains("licensed under")
        || lower.contains("apache license")
}

/// Mirrors IDEA's `JavadocBlankLinesInspection`: flags a blank doc line (`*` only)
/// between two non-empty description paragraphs (without `<p>` / block HTML tags / `@tag`).
fn check_javadoc_blank_lines(
    report: &mut Collector<'_>,
    node: Node<'_>,
    text: &str,
    raw: &str,
    base: usize,
) -> Result<()> {
    let inner = &raw[3..raw.len() - 2];
    let inner_base = base + 3;
    let lines = line_slices(inner);
    let mut snippets = inline_tags(inner)
        .filter(|tag| tag.name == "snippet")
        .peekable();
    let mut seen_desc = false;
    let mut in_pre = false;
    let mut prev_non_empty: Option<&str> = None;
    for (idx, &(line_off, line_str)) in lines.iter().enumerate() {
        while snippets.next_if(|tag| tag.end <= line_off).is_some() {}
        if snippets.peek().is_some_and(|tag| tag.start < line_off) {
            continue;
        }
        let trimmed = strip_doc_prefix(line_str);
        let lower = trimmed.to_ascii_lowercase();
        if let Some(open_pos) = lower.rfind("<pre>") {
            let close_pos = lower.rfind("</pre>");
            in_pre = close_pos.is_none_or(|c| c < open_pos);
        } else if lower.contains("</pre>") {
            in_pre = false;
        }
        if in_pre {
            if !trimmed.is_empty() {
                prev_non_empty = Some(trimmed);
            }
            continue;
        }
        if trimmed.starts_with('@') {
            break;
        }
        if !trimmed.is_empty() {
            seen_desc = true;
            prev_non_empty = Some(trimmed);
            continue;
        }
        if !seen_desc {
            continue;
        }
        // Mirrors IDEA's `JavadocBlankLinesInspection`: skip blank lines immediately
        // after an HTML block tag (or `<br>`), or immediately before an HTML block tag,
        // a block `@tag`, or the end of the comment.
        if prev_non_empty.is_some_and(ends_with_html_block_tag) {
            continue;
        }
        let next_non_empty = lines[idx + 1..]
            .iter()
            .map(|(_, l)| strip_doc_prefix(l))
            .find(|t| !t.is_empty());
        if let Some(next_txt) = next_non_empty
            && !next_txt.starts_with('@')
            && !starts_with_html_block_tag(next_txt)
        {
            let col_off = line_str.find('*').unwrap_or(0);
            warn(
                report,
                node,
                text,
                inner_base + line_off + col_off,
                BLANK_LINES,
                "Blank line will be ignored".to_owned(),
            )?;
        }
    }
    Ok(())
}

/// Mirrors IDEA's `BasicHtmlUtil.isHtmlBlockTag(tag, false) || "br".equalsIgnoreCase(tag)`.
fn is_html_block_or_br_tag(tag: &str) -> bool {
    matches!(
        tag.to_ascii_lowercase().as_str(),
        "p" | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "dir"
            | "menu"
            | "pre"
            | "dl"
            | "div"
            | "center"
            | "noscript"
            | "noframes"
            | "blockquote"
            | "form"
            | "isindex"
            | "hr"
            | "table"
            | "fieldset"
            | "address"
            | "map"
            | "body"
            | "object"
            | "applet"
            | "ins"
            | "del"
            | "dd"
            | "li"
            | "button"
            | "th"
            | "td"
            | "iframe"
            | "comment"
            | "br"
    )
}

fn ends_with_html_block_tag(line: &str) -> bool {
    let s = line.trim_end();
    if !s.ends_with('>') {
        return false;
    }
    let Some(lt) = s.rfind('<') else {
        return false;
    };
    let inner = s[lt + 1..s.len() - 1].trim();
    let tag = inner
        .trim_start_matches('/')
        .trim_end_matches('/')
        .split_whitespace()
        .next()
        .unwrap_or("");
    is_html_block_or_br_tag(tag)
}

fn starts_with_html_block_tag(line: &str) -> bool {
    let s = line.trim_start();
    let Some(rest) = s.strip_prefix('<') else {
        return false;
    };
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let end = rest
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .unwrap_or(rest.len());
    let tag = &rest[..end];
    !tag.is_empty() && rest[end..].contains('>') && is_html_block_or_br_tag(tag)
}

fn next_declaration_sibling<'a>(comment: Node<'a>, text: &str) -> Option<Node<'a>> {
    let mut sib = comment.next_sibling();
    while let Some(s) = sib {
        if s.kind() == "block_comment" && text[s.byte_range()].starts_with("/**") {
            return None;
        }
        if matches!(s.kind(), "line_comment" | "block_comment") {
            sib = s.next_sibling();
            continue;
        }
        return Some(s);
    }
    None
}

fn check_method_tags(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    file: u32,
    node: Node<'_>,
    decl: Node<'_>,
    text: &str,
) -> Result<()> {
    let base = node.start_byte() + 3;
    let doc = &text[base..node.end_byte() - 2];
    let Some(name_node) = decl.child_by_field_name("name") else {
        return Ok(());
    };
    let method_name = &text[name_node.byte_range()];
    let unit = r.db.unit(file);
    for tag in block_tags(doc) {
        report.budget.check()?;
        let (at, value) = tag.value();
        let missing = match tag.name {
            "return"
                if value.is_empty()
                    && decl
                        .child_by_field_name("type")
                        .is_some_and(|ty| &text[ty.byte_range()] != "void") =>
            {
                Some((tag.start, "@return".to_owned()))
            }
            "param" => {
                let end = value.find(char::is_whitespace).unwrap_or(value.len());
                let (name, rest) = value.split_at(end);
                (!name.is_empty() && trim_doc_lines(rest).is_empty())
                    .then(|| (at, format!("@param {name}")))
            }
            "throws" | "exception" => {
                let exception = value
                    .split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '.')))
                    .next()
                    .unwrap_or("");
                if !exception.starts_with(|c: char| c.is_alphabetic() || matches!(c, '_' | '$')) {
                    continue;
                }
                let simple = exception.rsplit('.').next().unwrap_or(exception);
                let fqn = resolve_exception_fqn(unit, exception);
                if !is_unchecked_exception(r, simple, &fqn)
                    && !declares_exception(r, unit, decl, text, simple, &fqn)
                {
                    warn(
                        report,
                        node,
                        text,
                        base + at,
                        DECLARATION,
                        format!("{exception} is not declared to be thrown by method {method_name}"),
                    )?;
                }
                trim_doc_lines(&value[exception.len()..])
                    .is_empty()
                    .then(|| (tag.start, format!("@{}", tag.name)))
            }
            _ => None,
        };
        if let Some((offset, label)) = missing {
            warn(
                report,
                node,
                text,
                base + offset,
                DECLARATION,
                format!("'{label}' tag description is missing"),
            )?;
        }
    }
    Ok(())
}

fn declares_exception(
    r: &Resolver<'_>,
    unit: &rivo_syntax::Unit,
    decl: Node<'_>,
    text: &str,
    simple: &str,
    fqn: &str,
) -> bool {
    let Some(throws) = decl
        .children(&mut decl.walk())
        .find(|child| child.kind() == "throws")
    else {
        return false;
    };
    throws.named_children(&mut throws.walk()).any(|ty| {
        let declared = text[ty.byte_range()].trim();
        let target = resolve_exception_fqn(unit, declared);
        declared.rsplit('.').next() == Some(simple)
            || target == fqn
            || matches!(
                target.as_str(),
                "java.lang.Throwable" | "java.lang.Exception"
            ) && fqn != "java.lang.Throwable"
            || is_subtype_in_db(r, fqn, &target)
    })
}

fn resolve_exception_fqn(unit: &rivo_syntax::Unit, name: &str) -> String {
    if name.contains('.') {
        return name.to_owned();
    }
    for imp in &unit.imports {
        if !imp.is_static && imp.path.rsplit('.').next().is_some_and(|last| last == name) {
            return imp.path.clone();
        }
    }
    if matches!(
        name,
        "Throwable"
            | "Exception"
            | "RuntimeException"
            | "Error"
            | "IllegalArgumentException"
            | "IllegalStateException"
            | "NullPointerException"
            | "IndexOutOfBoundsException"
            | "ArrayIndexOutOfBoundsException"
            | "StringIndexOutOfBoundsException"
            | "UnsupportedOperationException"
            | "ClassCastException"
            | "NumberFormatException"
            | "ArithmeticException"
            | "SecurityException"
            | "NegativeArraySizeException"
            | "ArrayStoreException"
            | "EnumConstantNotPresentException"
            | "TypeNotPresentException"
            | "AssertionError"
            | "OutOfMemoryError"
            | "StackOverflowError"
            | "LinkageError"
            | "NoClassDefFoundError"
            | "ClassNotFoundException"
            | "CloneNotSupportedException"
            | "InstantiationException"
            | "IllegalAccessException"
            | "InterruptedException"
            | "NoSuchFieldException"
            | "NoSuchMethodException"
            | "ReflectiveOperationException"
    ) {
        return format!("java.lang.{name}");
    }
    if unit.package.is_empty() {
        name.to_owned()
    } else {
        format!("{}.{name}", unit.package)
    }
}

fn is_unchecked_exception(r: &Resolver<'_>, simple: &str, fqn: &str) -> bool {
    if matches!(
        fqn,
        "java.lang.RuntimeException"
            | "java.lang.Error"
            | "java.lang.IllegalArgumentException"
            | "java.lang.IllegalStateException"
            | "java.lang.NullPointerException"
            | "java.lang.IndexOutOfBoundsException"
            | "java.lang.ArrayIndexOutOfBoundsException"
            | "java.lang.StringIndexOutOfBoundsException"
            | "java.lang.UnsupportedOperationException"
            | "java.lang.ClassCastException"
            | "java.lang.NumberFormatException"
            | "java.lang.ArithmeticException"
            | "java.lang.SecurityException"
            | "java.lang.NegativeArraySizeException"
            | "java.lang.ArrayStoreException"
            | "java.lang.EnumConstantNotPresentException"
            | "java.lang.TypeNotPresentException"
            | "java.lang.AssertionError"
            | "java.lang.OutOfMemoryError"
            | "java.lang.StackOverflowError"
            | "java.lang.LinkageError"
            | "java.lang.NoClassDefFoundError"
            | "java.util.NoSuchElementException"
            | "java.util.ConcurrentModificationException"
            | "java.util.EmptyStackException"
            | "java.util.MissingResourceException"
            | "java.nio.BufferOverflowException"
            | "java.nio.BufferUnderflowException"
            | "java.io.UncheckedIOException"
    ) {
        return true;
    }
    if simple == "RuntimeException" || simple == "Error" {
        return true;
    }
    if is_subtype_in_db(r, fqn, "java.lang.RuntimeException")
        || is_subtype_in_db(r, fqn, "java.lang.Error")
    {
        return true;
    }
    // If the exception type cannot be resolved anywhere and is not a standard
    // checked JDK exception, avoid false positives on unknown unchecked types.
    if !matches!(
        fqn,
        "java.lang.Throwable"
            | "java.lang.Exception"
            | "java.lang.ClassNotFoundException"
            | "java.lang.CloneNotSupportedException"
            | "java.lang.InstantiationException"
            | "java.lang.IllegalAccessException"
            | "java.lang.InterruptedException"
            | "java.lang.NoSuchFieldException"
            | "java.lang.NoSuchMethodException"
            | "java.lang.ReflectiveOperationException"
            | "java.io.IOException"
            | "java.sql.SQLException"
            | "java.text.ParseException"
    ) && r.db.types_named(fqn).is_empty()
    {
        return true;
    }
    false
}

fn is_subtype_in_db(r: &Resolver<'_>, sub_fqn: &str, sup_fqn: &str) -> bool {
    let sup_simple = sup_fqn.strip_prefix("java.lang.");
    sub_fqn == sup_fqn
        || r.assignable_types(sub_fqn)
            .iter()
            .any(|t| t == sup_fqn || sup_simple.is_some_and(|s| t == s))
}

/// Mirrors IDEA's `JavadocLinkAsPlainTextInspection`:
/// reports `http://` / `https://` URLs in Javadoc comments unless inside `@see`,
/// `{@code ...}` / `{@link ...}`, an HTML tag attribute (`<a href="...">`), or
/// content of an HTML tag with attributes (`<a href="...">http://...</a>`).
fn check_plain_links(
    report: &mut Collector<'_>,
    node: Node<'_>,
    text: &str,
    raw: &str,
    base: usize,
) -> Result<()> {
    let inner = &raw[3..raw.len() - 2];
    let inner_base = base + 3;
    let mut in_see = false;
    for (line_off, line_str) in line_slices(inner) {
        let trimmed = strip_doc_prefix(line_str);
        if let Some(after_at) = trimmed.strip_prefix('@') {
            let tag = after_at.split(char::is_whitespace).next().unwrap_or("");
            in_see = tag == "see";
        }
        if in_see {
            continue;
        }
        let mut search_from = 0usize;
        while search_from < line_str.len() {
            let rest = &line_str[search_from..];
            let found = match (rest.find("https://"), rest.find("http://")) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) | (None, Some(a)) => Some(a),
                (None, None) => None,
            };
            let Some(rel) = found else {
                break;
            };
            let pos = search_from + rel;
            let url_len = line_str[pos..]
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | '}')
                })
                .unwrap_or(line_str.len() - pos);
            let url_start = line_off + pos;
            let url_end = url_start + url_len;
            let prefix = &inner[..url_start];
            let suffix = &inner[url_end..];
            let already_linked = inside_inline_tag(prefix)
                || is_html_tag_attribute(prefix, suffix)
                || is_content_of_attr_tag(prefix, suffix);
            if !already_linked {
                warn(
                    report,
                    node,
                    text,
                    inner_base + url_start,
                    PLAIN_LINK,
                    "Link specified as plain text".to_owned(),
                )?;
            }
            search_from = pos + url_len.max(7);
        }
    }
    Ok(())
}

fn inside_inline_tag(prefix: &str) -> bool {
    if let Some(open) = prefix.rfind("{@")
        && !prefix[open..].contains('}')
    {
        return true;
    }
    false
}

/// Mirrors `JavadocLinkAsPlainTextInspection.isHtmlTagAttribute`:
/// `<tag ... attr="` before URL and `...>` after URL (with no `>` before URL),
/// ignoring Javadoc `\n *` line-continuation prefixes just like IDEA's `WHITESPACE_STAR`.
fn is_html_tag_attribute(prefix: &str, suffix: &str) -> bool {
    let Some(lt) = prefix.rfind('<') else {
        return false;
    };
    let tag_part = &prefix[lt + 1..];
    if tag_part.contains('>') {
        return false;
    }
    let cleaned = strip_javadoc_line_stars(tag_part);
    let trimmed = cleaned.trim_end();
    let trimmed = trimmed
        .strip_suffix('"')
        .or_else(|| trimmed.strip_suffix('\''))
        .unwrap_or(trimmed)
        .trim_end();
    trimmed.ends_with('=') && suffix.contains('>')
}

fn strip_javadoc_line_stars(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut first = true;
    for line in s.split('\n') {
        if !first {
            out.push(' ');
        }
        first = false;
        let t = line.trim_start();
        out.push_str(t.strip_prefix('*').unwrap_or(t));
    }
    out
}

/// Mirrors `JavadocLinkAsPlainTextInspection.isContentOfATag`:
/// `<tag attr=...>...</tag>` surrounding the URL (note: bare `<code>...</code>` without
/// attributes does NOT match IDEA's `START_TAG = <\w+\s+\w+\s*=...>`, matching IDEA 2026.3.1).
fn is_content_of_attr_tag(prefix: &str, suffix: &str) -> bool {
    let Some(open_lt) = prefix.rfind('<') else {
        return false;
    };
    let after_lt = &prefix[open_lt + 1..];
    if after_lt.starts_with('/') {
        return false;
    }
    let Some(gt) = after_lt.find('>') else {
        return false;
    };
    let tag_header = &after_lt[..gt];
    let Some((tag_name, attrs)) = tag_header.split_once(char::is_whitespace) else {
        return false;
    };
    if tag_name.is_empty() || !attrs.contains('=') {
        return false;
    }
    let close_tag = format!("</{tag_name}>");
    let lower_suffix = suffix.to_ascii_lowercase();
    lower_suffix.contains(&close_tag.to_ascii_lowercase())
}

fn strip_doc_prefix(line: &str) -> &str {
    let s = line.trim_start();
    match s.strip_prefix('*') {
        Some(rest) => rest.trim(),
        None => s.trim(),
    }
}

/// Mirrors IDEA's `JavaDocReferenceInspection` (`HighlightDisplayLevel.ERROR`):
/// checks `{@link ...}` / `{@linkplain ...}` type references in attached Javadoc
/// comments and reports unresolved class (and its `#member`) symbols as `ERROR`.
#[allow(clippy::too_many_arguments)]
fn check_javadoc_references(
    report: &mut Collector<'_>,
    r: &Resolver<'_>,
    classpath: &CheckClasspath,
    file: u32,
    node: Node<'_>,
    owner_decl: Option<Node<'_>>,
    text: &str,
    raw: &str,
    base: usize,
    check_deprecation: bool,
) -> Result<()> {
    let unit = r.db.unit(file);
    let inside_deprecated = owner_decl.is_some_and(|d| decl_or_enclosing_is_deprecated(d, text));
    let inner = &raw[3..raw.len() - 2];
    let inner_base = base + 3;
    for tag in inline_tags(inner) {
        if !tag.closed
            || !matches!(tag.name, "link" | "linkplain")
            || !tag.body.starts_with(char::is_whitespace)
        {
            continue;
        }
        let body_rel = tag.value_start();
        let tag_body = tag.body;
        // Skip leading whitespace and `*` line continuations.
        let mut trim_off = 0usize;
        let bytes = tag_body.as_bytes();
        while trim_off < bytes.len()
            && (bytes[trim_off].is_ascii_whitespace() || bytes[trim_off] == b'*')
        {
            trim_off += 1;
        }
        let rest = &tag_body[trim_off..];
        // Split target token up to whitespace outside parentheses.
        let mut paren_depth = 0usize;
        let mut target_end = rest.len();
        for (i, ch) in rest.char_indices() {
            match ch {
                '(' => paren_depth += 1,
                ')' => paren_depth = paren_depth.saturating_sub(1),
                c if c.is_whitespace() && paren_depth == 0 => {
                    target_end = i;
                    break;
                }
                _ => {}
            }
        }
        let target = &rest[..target_end];
        if target.is_empty() || target.starts_with('#') || target.contains('\n') {
            continue;
        }
        let target_abs = inner_base + body_rel + trim_off;
        let (cls_part, member_opt) = match target.find('#') {
            Some(hash) => (&target[..hash], Some((hash + 1, &target[hash + 1..]))),
            None => (target, None),
        };
        if cls_part.is_empty()
            || !cls_part
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            || !cls_part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '.'))
        {
            continue;
        }
        // Only check type-like names (starting with uppercase or qualified `pkg.Type`),
        // skipping bare package references like `{@link java.util}`.
        let last_seg = cls_part.rsplit('.').next().unwrap_or(cls_part);
        if !last_seg.starts_with(|c: char| c.is_ascii_uppercase()) {
            continue;
        }
        let highlight_abs = target_abs + (cls_part.len() - last_seg.len());
        if !javadoc_type_exists(r, classpath, unit, cls_part) {
            if !crate::suppression::java(node, text, highlight_abs, REFERENCE) {
                report.add(
                    report.lines.position(highlight_abs)?,
                    Severity::Error,
                    Some(REFERENCE),
                    format!("Cannot resolve symbol '{cls_part}'"),
                );
            }
            if let Some((m_rel, member_raw)) = member_opt
                && !member_raw.is_empty()
            {
                let member_abs = target_abs + m_rel;
                if !crate::suppression::java(node, text, member_abs, REFERENCE) {
                    report.add(
                        report.lines.position(member_abs)?,
                        Severity::Error,
                        Some(REFERENCE),
                        format!("Cannot resolve symbol '{member_raw}'"),
                    );
                }
            }
        } else if check_deprecation
            && !inside_deprecated
            && member_opt.is_none()
            && let Some(fqn) = resolve_deprecated_javadoc_type(r, file, unit, cls_part)
        {
            warn(
                report,
                node,
                text,
                highlight_abs,
                "Deprecation",
                format!("'{fqn}' is deprecated"),
            )?;
        }
    }
    // Service tags and @see have class references even if the block tag
    // is not allowed on the current declaration.
    for tag in block_tags(inner) {
        if !matches!(tag.name, "see" | "uses" | "provides") {
            continue;
        }
        let (at, rest) = tag.value();
        if rest.is_empty() || rest.starts_with(['"', '<', '#']) {
            continue;
        }
        let mut paren_depth = 0usize;
        let mut target_end = rest.len();
        for (i, ch) in rest.char_indices() {
            match ch {
                '(' => paren_depth += 1,
                ')' => paren_depth = paren_depth.saturating_sub(1),
                c if c.is_whitespace() && paren_depth == 0 => {
                    target_end = i;
                    break;
                }
                _ => {}
            }
        }
        let target = &rest[..target_end];
        let (cls_part, member_opt) = match target.find('#') {
            Some(hash) => (&target[..hash], Some((hash + 1, &target[hash + 1..]))),
            None => (target, None),
        };
        if cls_part.is_empty()
            || !cls_part
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            || !cls_part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '.'))
        {
            continue;
        }
        let last_seg = cls_part.rsplit('.').next().unwrap_or(cls_part);
        if !last_seg.starts_with(|c: char| c.is_ascii_uppercase()) {
            continue;
        }
        if !javadoc_type_exists(r, classpath, unit, cls_part) {
            let target_abs = inner_base + at;
            let highlight_abs = target_abs + (cls_part.len() - last_seg.len());
            if !crate::suppression::java(node, text, highlight_abs, REFERENCE) {
                report.add(
                    report.lines.position(highlight_abs)?,
                    Severity::Error,
                    Some(REFERENCE),
                    format!("Cannot resolve symbol '{cls_part}'"),
                );
            }
            if let Some((m_rel, member_raw)) = member_opt
                && !member_raw.is_empty()
            {
                let member_abs = target_abs + m_rel;
                if !crate::suppression::java(node, text, member_abs, REFERENCE) {
                    report.add(
                        report.lines.position(member_abs)?,
                        Severity::Error,
                        Some(REFERENCE),
                        format!("Cannot resolve symbol '{member_raw}'"),
                    );
                }
            }
        }
    }
    Ok(())
}

fn javadoc_type_exists(
    r: &Resolver<'_>,
    classpath: &CheckClasspath,
    unit: &rivo_syntax::Unit,
    cls: &str,
) -> bool {
    let exists_fqn = |fqn: &str| -> bool {
        !r.db.types_named(fqn).is_empty()
            || rivo_java_se::is_platform_type(fqn)
            || classpath.contains_class(fqn)
    };
    if cls.contains('.') {
        if exists_fqn(cls) {
            return true;
        }
        // Nested class `Outer.Inner` imported via `Outer` or same package.
        if let Some((outer, inner)) = cls.split_once('.') {
            for imp in &unit.imports {
                if !imp.is_static
                    && imp.path.rsplit('.').next() == Some(outer)
                    && (exists_fqn(&format!("{}.{inner}", imp.path))
                        || exists_fqn(&format!("{}${inner}", imp.path)))
                {
                    return true;
                }
            }
            if !unit.package.is_empty()
                && (exists_fqn(&format!("{}.{cls}", unit.package))
                    || exists_fqn(&format!("{}.{outer}${inner}", unit.package)))
            {
                return true;
            }
        }
        return false;
    }
    // Same file declaration or type parameter.
    if unit
        .symbols
        .iter()
        .any(|s| (s.kind.is_type() && s.name == cls) || s.type_params.iter().any(|tp| tp == cls))
    {
        return true;
    }
    // Explicit & wildcard imports.
    for imp in &unit.imports {
        if imp.is_static {
            continue;
        }
        if let Some(pkg) = imp.path.strip_suffix(".*") {
            if exists_fqn(&format!("{pkg}.{cls}")) {
                return true;
            }
        } else if imp.path.rsplit('.').next() == Some(cls) {
            if exists_fqn(&imp.path) {
                return true;
            }
            // Explicit import to an external class when no classpath is configured: assume valid.
            return !classpath.contains_class("java.lang.Object")
                && r.db.types_named(&imp.path).is_empty();
        }
    }
    // Same package.
    if !unit.package.is_empty() && exists_fqn(&format!("{}.{cls}", unit.package)) {
        return true;
    }
    // Implicit `java.lang.*`.
    if rivo_java_se::is_platform_type(&format!("java.lang.{cls}")) {
        return true;
    }
    // Default package.
    exists_fqn(cls)
}

fn decl_or_enclosing_is_deprecated(decl: Node<'_>, text: &str) -> bool {
    let mut cur = Some(decl);
    while let Some(node) = cur {
        if let Some(mods) = node.named_child(0).filter(|n| n.kind() == "modifiers") {
            let mut c = mods.walk();
            for ch in mods.named_children(&mut c) {
                if matches!(ch.kind(), "marker_annotation" | "annotation")
                    && ch.child_by_field_name("name").is_some_and(|n| {
                        matches!(&text[n.byte_range()], "Deprecated" | "java.lang.Deprecated")
                    })
                {
                    return true;
                }
            }
        }
        cur = node.parent();
    }
    false
}

/// Resolves a Javadoc `{@link ...}` type token to a workspace `@Deprecated` type FQN,
/// excluding targets declared in the same file (`IGNORE_IN_SAME_OUTERMOST_CLASS = true`).
fn resolve_deprecated_javadoc_type(
    r: &Resolver<'_>,
    file: u32,
    unit: &rivo_syntax::Unit,
    cls: &str,
) -> Option<String> {
    let mut candidates = Vec::new();
    if cls.contains('.') {
        candidates.push(cls.to_owned());
        if !unit.package.is_empty() {
            candidates.push(format!("{}.{cls}", unit.package));
        }
    } else {
        for imp in &unit.imports {
            if !imp.is_static {
                if let Some(pkg) = imp.path.strip_suffix(".*") {
                    candidates.push(format!("{pkg}.{cls}"));
                } else if imp.path.rsplit('.').next() == Some(cls) {
                    candidates.push(imp.path.clone());
                }
            }
        }
        if !unit.package.is_empty() {
            candidates.push(format!("{}.{cls}", unit.package));
        }
        candidates.push(cls.to_owned());
    }
    for fqn in candidates {
        if let [sym_id] = r.db.types_named(&fqn) {
            if sym_id.file == file {
                return None;
            }
            let sym = r.db.symbol(*sym_id);
            let target_unit = r.db.unit(sym_id.file);
            let is_dep = sym.annotated("Deprecated").is_some_and(|a| {
                matches!(
                    rivo_java::annotations::imported(target_unit, &a.name),
                    "Deprecated" | "java.lang.Deprecated"
                )
            });
            if is_dep {
                return Some(r.db.fqn(*sym_id));
            }
            return None;
        }
    }
    None
}

fn line_slices(s: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (idx, ch) in s.char_indices() {
        if ch == '\n' {
            out.push((start, &s[start..idx]));
            start = idx + 1;
        }
    }
    out.push((start, &s[start..]));
    out
}
