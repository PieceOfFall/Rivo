//! Expanded Java 8 doc comment nodes. JavaDocParser collapses adjacent
//! comment data and horizontal whitespace. Leading stars, line breaks,
//! tags, and reference holders still have their own visits.
use super::OWNER_VISIT_LIMIT;

fn skip_space(text: &mut &str) -> u32 {
    let trimmed = text.trim_start();
    let space = u32::from(trimmed.len() != text.len());
    *text = trimmed;
    space
}

fn reference(name: &str) -> u32 {
    // Lazy holder + (code reference, identifier, parameter list) with a
    // Java token for the dot before each additional reference.
    4 * name.split('.').filter(|part| !part.is_empty()).count() as u32
}

fn method_type(ty: &str) -> u32 {
    let name = ty.trim().trim_end_matches("[]");
    let atom = match name {
        "boolean" | "byte" | "short" | "int" | "long" | "float" | "double" | "char" => 3,
        _ => 1 + reference(name),
    };
    atom + 3 * ty.matches("[]").count() as u32 + u32::from(ty.starts_with(char::is_whitespace))
}

fn see_value(value: &str) -> u32 {
    let Some((class, member)) = value.split_once('#') else {
        return reference(value);
    };
    // Method or field reference, '#', and member identifier.
    let mut nodes = reference(class) + 3;
    if let Some((_, parameters)) = member.split_once('(') {
        let types = parameters.trim_end_matches(')');
        nodes += 3; // both parentheses and the nested tag value
        if !types.is_empty() {
            nodes +=
                types.split(',').map(method_type).sum::<u32>() + types.matches(',').count() as u32;
        }
    }
    nodes
}

fn tag_value<'a>(tag: &str, inline: bool, text: &'a str) -> (u32, &'a str) {
    let mut rest = text;
    let space = skip_space(&mut rest);
    if rest.is_empty() {
        return (space, rest);
    }
    // These lexer states read free-form data without a tag value.
    if matches!(
        tag,
        "return" | "author" | "deprecated" | "serial" | "implNote" | "hidden"
    ) || (inline && matches!(tag, "code" | "literal"))
        || (tag == "see" && rest.starts_with(['"', '<']))
    {
        return (space, rest);
    }
    let mut depth = 0usize;
    let end = rest
        .find(|c: char| {
            match c {
                '(' | '<' => depth += 1,
                ')' | '>' => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0 && c.is_whitespace()
        })
        .unwrap_or(rest.len());
    let (value, mut rest) = rest.split_at(end);
    let nodes = match (inline, tag) {
        (true, "link" | "linkplain" | "value") | (false, "see") => see_value(value),
        (false, "throws" | "exception" | "provides" | "uses") | (true, "inheritDoc") => {
            1 + reference(value)
        }
        (false, "param") if value.starts_with('<') && value.ends_with('>') => {
            // The lexer leaves the angle bracket state at '>'. Subsequent
            // horizontal space is merged into comment data.
            return (space + 4, rest);
        }
        _ => 2, // parameter reference or simple tag value, plus token
    };
    (space + nodes + skip_space(&mut rest), rest)
}

fn tag(text: &str, inline: bool) -> (u32, &str) {
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let (name, tail) = text.split_at(end);
    let (value, data) = tag_value(name, inline, tail);
    (2 + value, data) // tag and tag name
}

fn data(mut text: &str) -> u32 {
    let mut nodes = 0;
    while let Some((before, rest)) = text.split_once("{@") {
        let Some((item, after)) = rest.split_once('}') else {
            break;
        };
        let (inner, content) = tag(item, true);
        nodes += u32::from(!before.is_empty()) + 2 + inner + u32::from(!content.is_empty());
        if nodes >= OWNER_VISIT_LIMIT {
            return OWNER_VISIT_LIMIT;
        }
        text = after;
    }
    nodes + u32::from(!text.is_empty())
}

fn body_nodes(body: &str) -> u32 {
    let trimmed = body.trim_start();
    if let Some(name) = trimmed.strip_prefix('@') {
        let (header, tail) = tag(name, false);
        u32::from(trimmed.len() != body.len()) + header + data(tail)
    } else {
        data(body)
    }
}

/// JavaLexer.getClosingMarkdownComment joins adjacent triple-slash lines.
/// There is a single comment node, with a leading token on each line.
/// Line breaks between tokens have already been counted by the cursor.
pub(super) fn line(node: tree_sitter::Node<'_>, source: &str) -> u32 {
    let Some(mut body) = source[node.byte_range()].strip_prefix("///") else {
        return 1;
    };
    let joined = node.prev_sibling().is_some_and(|prev| {
        prev.kind() == "line_comment"
            && source[prev.byte_range()].starts_with("///")
            && super::super::ranges::breaks(&source[prev.end_byte()..node.start_byte()]) == 1
    });
    if joined {
        return 1 + body_nodes(body);
    }
    // A further slash is part of the value syntax.
    if let Some(rest) = body.strip_prefix('/') {
        return 4 + data(rest);
    }
    2 + skip_space(&mut body) + body_nodes(body)
}

pub(super) fn nodes(comment: &str) -> u32 {
    let Some(mut text) = comment
        .strip_prefix("/**")
        .and_then(|s| s.strip_suffix("*/"))
    else {
        return 1;
    };
    let mut visits = 3; // comment, start and end tokens
    while !text.is_empty() && visits < OWNER_VISIT_LIMIT {
        visits += skip_space(&mut text);
        let end = text.find(['\r', '\n']).unwrap_or(text.len());
        let (line, rest) = text.split_at(end);
        text = rest;
        let body = line.trim_start_matches('*');
        visits += u32::from(body.len() != line.len());
        visits += body_nodes(body);
    }
    visits.min(OWNER_VISIT_LIMIT)
}
