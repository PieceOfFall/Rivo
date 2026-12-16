//! Format only the gaps between lexical units. A second parse must preserve
//! all named and unnamed syntax nodes and every non-whitespace token.
use crate::style::Style;
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_syntax::{Lang, syntax_tree};
use tree_sitter::Node;

#[derive(Clone, Copy)]
struct Token<'a> {
    raw: &'a str,
    parent: &'static str,
    start: usize,
    end: usize,
}
impl Token<'_> {
    fn generics(self) -> bool {
        matches!(
            self.parent,
            "type_arguments" | "type_parameters" | "type_projection" | "type_constraints"
        )
    }
    fn array(self) -> bool {
        matches!(
            self.parent,
            "array_initializer" | "element_value_array_initializer" | "collection_literal"
        )
    }
    fn unary(self) -> bool {
        matches!(
            self.parent,
            "unary_expression" | "prefix_expression" | "update_expression"
        )
    }
}

// Java's grammar includes a CR in the line_comment node on CRLF files.
// Treat the complete line ending as whitespace when editing and comparing.
fn token_end(node: Node<'_>, src: &str) -> usize {
    let end = node.end_byte();
    if node.kind() == "line_comment" && src[node.byte_range()].ends_with('\r') {
        end - 1
    } else {
        end
    }
}

fn lexical<'a>(root: Node<'_>, src: &'a str, budget: &Budget) -> Result<Vec<Token<'a>>> {
    let mut stack = vec![root];
    let mut tokens = vec![];
    while let Some(node) = stack.pop() {
        if tokens.len() % 512 == 0 {
            budget.check()?;
        }
        if node.child_count() == 0
            || matches!(
                node.kind(),
                "string_literal"
                    | "character_literal"
                    | "text_block"
                    | "multiline_string_literal"
                    | "line_comment"
                    | "block_comment"
                    | "multiline_comment"
                    | "string_template"
            )
        {
            if node.end_byte() <= node.start_byte() {
                continue;
            }
            tokens.push(Token {
                raw: &src[node.start_byte()..token_end(node, src)],
                start: node.start_byte(),
                end: token_end(node, src),
                parent: node.parent().map_or("", |p| p.kind()),
            });
            ensure!(
                tokens.len() <= 500_000,
                "Too many tokens for one formatting request"
            );
        } else {
            let first = stack.len();
            stack.extend(node.children(&mut node.walk()));
            stack[first..].reverse();
        }
    }
    Ok(tokens)
}

pub(super) fn same_tree(
    a: Node<'_>,
    s: &str,
    b: Node<'_>,
    t: &str,
    budget: &Budget,
) -> Result<bool> {
    let mut stack = vec![(a, b)];
    let mut count = 0;
    while let Some((left, right)) = stack.pop() {
        count += 1;
        if count % 512 == 0 {
            budget.check()?;
        }
        if left.kind() != right.kind()
            || left.child_count() != right.child_count()
            || left.is_missing() != right.is_missing()
            || (left.child_count() == 0
                && s[left.start_byte()..token_end(left, s)]
                    != t[right.start_byte()..token_end(right, t)])
        {
            return Ok(false);
        }
        stack.extend(
            left.children(&mut left.walk())
                .zip(right.children(&mut right.walk())),
        );
    }
    Ok(true)
}

#[derive(PartialEq, Eq)]
enum Space {
    None,
    Single,
    Line,
    Blank,
    Keep,
}
fn gap(prev: Token<'_>, next: Token<'_>, old: &str, style: &Style, lang: Lang) -> Space {
    use Space::*;
    let (a, b) = (prev.raw, next.raw);
    if !old.trim().is_empty() {
        return Keep;
    }
    let newline = old.contains('\n');
    let blank = old.matches('\n').count() > 1;
    if a.starts_with("//") || a.starts_with("#!") || (a.starts_with("/*") && newline) {
        return if blank { Blank } else { Line };
    }
    if b.starts_with("//") && !newline {
        return Single;
    }
    if a == "{" && b == "}" {
        return None;
    }
    if (a == "{" && !prev.array()) || (b == "}" && !next.array()) {
        return Line;
    }
    if a == ";" && prev.parent != "for_statement" {
        if prev.parent == "package_declaration"
            || (prev.parent == "import_declaration" && b != "import")
            || blank
        {
            return Blank;
        }
        return Line;
    }
    if a == "}"
        && !prev.array()
        && !matches!(
            b,
            ")" | "]" | ";" | "," | "." | "else" | "catch" | "finally" | "while" | "?."
        )
    {
        return if blank { Blank } else { Line };
    }
    if b == "{" && !next.array() {
        return if style.next_brace { Line } else { Single };
    }
    if newline
        && (lang == Lang::Kotlin
            || blank
            || b.starts_with('/')
            || a == ")"
            || a == ","
            || a == "("
            || matches!(
                prev.parent,
                "marker_annotation" | "annotation" | "modifiers"
            )
            || b == "."
            || b == ")")
    {
        return if blank { Blank } else { Line };
    }
    if matches!(b, ")" | "]" | ";" | "," | "." | "::" | "..." | "?." | "!!")
        || matches!(a, "(" | "[" | "." | "::" | "@" | "?." | "!")
        || (a == "{" && prev.array())
        || (b == "}" && next.array())
    {
        return None;
    }
    if b == "(" {
        return if matches!(
            a,
            "if" | "for"
                | "while"
                | "switch"
                | "catch"
                | "synchronized"
                | "try"
                | "when"
                | "return"
                | "throw"
                | "assert"
                | "="
                | "->"
                | "+"
                | "-"
                | "&&"
                | "||"
        ) || (style.space_before_paren && next.parent == "argument_list")
        {
            Single
        } else {
            None
        };
    }
    if b == "[" && !matches!(a, "=" | "," | "return") {
        return None;
    }
    if (next.generics() && matches!(b, "<" | ">") && next.parent != "type_parameters")
        || (next.generics() && b == ">")
        || (prev.generics() && a == "<")
        || (next.parent == "type_parameters"
            && b == "<"
            && !matches!(
                a,
                "public" | "private" | "protected" | "static" | "final" | "default" | "fun"
            ))
    {
        return None;
    }
    if (prev.unary() && matches!(a, "-" | "+" | "~" | "++" | "--"))
        || (matches!(b, "++" | "--") && next.unary())
        || (b == ":"
            && matches!(
                next.parent,
                "switch_label"
                    | "labeled_statement"
                    | "parameter"
                    | "variable_declaration"
                    | "function_declaration"
                    | "class_parameter"
            ))
        || (lang == Lang::Kotlin && b == "?" && next.parent == "nullable_type")
    {
        return None;
    }
    Single
}

pub(super) fn format(lang: Lang, src: &str, style: &Style, budget: &Budget) -> Result<String> {
    let original = syntax_tree(lang, src, budget)?;
    ensure!(
        !original.root_node().has_error()
            || rivo_syntax::parse(lang, src, budget)?
                .diagnostics
                .is_empty(),
        "Fix syntax errors before formatting"
    );
    let tokens = lexical(original.root_node(), src, budget)?;
    let Some(first) = tokens.first() else {
        return Ok(src.into());
    };
    let mut output = String::with_capacity(src.len());
    output.push_str(src[..first.start].trim_end());
    let mut depth = 0usize;
    let mut parens = 0usize;
    let mut disabled = false;
    for (n, &token) in tokens.iter().enumerate() {
        if n % 512 == 0 {
            budget.check()?;
        }
        match token.raw {
            "}" if !token.array() => depth = depth.saturating_sub(1),
            ")" | "]" => parens = parens.saturating_sub(1),
            _ => {}
        }
        if n != 0 {
            let previous = tokens[n - 1];
            let old = &src[previous.end..token.start];
            let space = if disabled {
                Space::Keep
            } else {
                gap(previous, token, old, style, lang)
            };
            match space {
                Space::Keep => output.push_str(old),
                Space::None => {}
                Space::Single => output.push(' '),
                Space::Blank | Space::Line => {
                    if space == Space::Blank {
                        output.push_str(style.eol);
                    }
                    output.push_str(style.eol);
                    let levels = depth + usize::from(parens > 0 && token.raw != "}");
                    ensure!(levels <= 256, "Source nesting is too deep to format");
                    for _ in 0..levels {
                        output.push_str(&style.indent);
                    }
                }
            }
        }
        output.push_str(token.raw);
        if token.raw.starts_with('/') && token.raw.contains("@formatter:off") {
            disabled = true;
        }
        if token.raw.starts_with('/') && token.raw.contains("@formatter:on") {
            disabled = false;
        }
        match token.raw {
            "{" if !token.array() => depth += 1,
            "(" | "[" => parens += 1,
            _ => {}
        }
        ensure!(
            output.len() <= 16 * 1024 * 1024,
            "Formatted file exceeds size limit"
        );
    }
    if style.trailing {
        output.push_str(style.eol);
    }
    let formatted = syntax_tree(lang, &output, budget)?;
    ensure!(
        same_tree(
            original.root_node(),
            src,
            formatted.root_node(),
            &output,
            budget
        )?,
        "Formatting would change the syntax tree. No changes applied"
    );
    Ok(output)
}
