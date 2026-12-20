//! Markdown shared between Java source and bytecode documentation.
use std::{collections::BTreeMap, sync::Arc};
pub const NBSP: char = '\u{a0}';

/// AnnotationDocGenerator filters declaration and type annotations
/// separately, after resolving the annotation class and its targets.
#[derive(Default, Clone, Copy)]
pub struct AnnotationStyle {
    pub documented: bool,
    pub type_use: bool,
    pub repeatable: bool,
}

impl AnnotationStyle {
    pub fn source(symbol: &rivo_syntax::Symbol) -> Self {
        let type_use = symbol.annotated("Target").is_some_and(|ann| {
            let raw = ann.args.trim();
            let targets = raw
                .strip_prefix("value")
                .and_then(|s| s.trim_start().strip_prefix('='))
                .unwrap_or(raw)
                .trim();
            targets.trim_matches(['{', '}']).split(',').any(|item| {
                matches!(
                    item.trim(),
                    "TYPE_USE"
                        | "ElementType.TYPE_USE"
                        | "java.lang.annotation.ElementType.TYPE_USE"
                )
            })
        });
        Self {
            documented: symbol.annotated("Documented").is_some(),
            type_use,
            repeatable: symbol.annotated("Repeatable").is_some(),
        }
    }
}

/// Attached source for a type or the selected compiled method.
pub struct DeclarationComment {
    pub parameters: Vec<String>,
    pub type_parameters: Vec<String>,
    pub raw: String,
}

/// IDEA's default keymap name for documentation help links
/// (`DefaultKeymap.getKeymapPresentableName` / `KeymapHelpIdPresenterImpl`).
const KEYMAP: &str = if cfg!(target_os = "macos") {
    "macOS"
} else if cfg!(target_os = "windows") {
    "Windows"
} else {
    "XWin"
};

pub fn inferred(annotation: &str) -> String {
    format!(
        "_@{annotation}_[](https://www.jetbrains.com/help/idea/2026.3/?inferred.annotations&keymap={KEYMAP}&utm_source=product&utm_medium=link&utm_campaign=IU&utm_content=2026.3)"
    )
}

pub fn external(annotation: &str) -> String {
    format!(
        "@{annotation}[](https://www.jetbrains.com/help/idea/2026.3/?external.annotations&keymap={KEYMAP}&utm_source=product&utm_medium=link&utm_campaign=IU&utm_content=2026.3)"
    )
}

pub fn code_link(name: &str, fqn: &str) -> String {
    format!("[\u{60}{name}\u{60}](psi_element://{fqn})")
}

pub fn type_link(name: &str, fqn: &str) -> String {
    let fence = "\u{60}\u{60}\u{60}";
    format!("[\n{fence}\n{name}\n{fence}\n](psi_element://{fqn})")
}

/// Extract a declaration's attached comment without its delimiters.
pub fn raw(src: &str, start: usize) -> Option<String> {
    src.get(..start)?;
    Some(crate::navigation::doc_comment(src, start).1)
}

/// The description, before the first block tag, of a source declaration.
/// Preserve inline tags across physical lines and explicit paragraph breaks.
pub fn description(src: &str, start: usize) -> Option<String> {
    let comment = raw(src, start)?;
    let body = comment
        .lines()
        .take_while(|line| !line.trim_start().starts_with('@'))
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    if body.len() > 262144 || body.is_empty() {
        return None;
    }
    let mut rest = body.as_str();
    let mut text = String::new();
    while let Some((before, tag)) = rest.split_once("{@") {
        text.push_str(before);
        let Some((item, after)) = tag.split_once('}') else {
            text += "{@";
            rest = tag;
            break;
        };
        let (kind, data) = item.split_once(' ').unwrap_or((item, ""));
        match kind {
            "code" => text += &format!("\u{60}{data}\u{60}"),
            "link" | "linkplain" => {
                let (target, label) = data.split_once(' ').unwrap_or((data, data));
                let ty = target.split('#').next().unwrap_or("");
                if kind == "link" && ty.contains('.') && ty.starts_with(char::is_lowercase) {
                    let suffix = if target.contains('#') && !target.contains('(') {
                        "()"
                    } else {
                        ""
                    };
                    text += &code_link(label, &format!("{target}{suffix}"));
                } else {
                    text += label;
                }
            }
            "literal" => text += data,
            _ => {}
        }
        rest = after;
    }
    text += rest;
    for (from, to) in [
        ("<em>", "_"),
        ("</em>", "_"),
        ("<i>", "_"),
        ("</i>", "_"),
        ("<strong>", "**"),
        ("</strong>", "**"),
        ("<code>", "\u{60}"),
        ("</code>", "\u{60}"),
        ("<p>", "\n"),
        ("</p>", "\n"),
        ("<br>", "\n"),
        ("<br/>", "\n"),
    ] {
        text = text.replace(from, to);
    }
    Some(
        text.lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

/// Retain the spaces after the line leader for preformatted examples.
/// Java 23 Markdown comments use the existing triple-slash extractor.
pub fn javadoc(src: &str, start: usize) -> Option<String> {
    let head = src.get(..start)?.trim_end();
    if let Some(body) = head.strip_suffix("*/") {
        let mark = body.rfind("/*")?;
        let content = body[mark..].strip_prefix("/**")?;
        return Some(
            content
                .lines()
                .map(|line| line.trim_start().strip_prefix('*').unwrap_or(line))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    raw(src, start)
}

/// Format type expressions consistently across source and SDK navigation.
/// Link only identifiers. Preserve wildcard bounds, arrays and varargs.
pub fn linked_type(raw: &str, link: impl Fn(&str) -> String) -> String {
    let mut text = String::new();
    let mut start = 0;
    let token = |out: &mut String, word: &str| {
        if word.is_empty() {
            return;
        }
        let stem = word.strip_suffix("...").unwrap_or(word);
        out.push_str(&link(stem));
        out.push_str(&word[stem.len()..]);
    };
    for (i, c) in raw.char_indices() {
        if matches!(c, '_' | '$' | '.') || c.is_alphanumeric() {
            continue;
        }
        token(&mut text, &raw[start..i]);
        text.push(c);
        start = i + c.len_utf8();
        if c == ',' && !raw[start..].starts_with(char::is_whitespace) {
            text.push(' ');
        }
    }
    token(&mut text, &raw[start..]);
    text
}

/// JavaDocUtil resolves references against all declarations in the selected
/// class file. Private fields can hide identically named public methods.
#[derive(Default)]
pub struct DocClass {
    pub interface: bool,
    pub signature: Option<String>,
    pub parents: Vec<String>,
    pub fields: BTreeMap<String, Option<String>>,
    pub methods: Vec<DocMethod>,
}

pub struct DocMethod {
    pub descriptor: String,
    pub flags: usize,
    pub name: String,
    /// Descriptor types retain erasure, including the array dimension of
    /// the last parameter of a variable arity method.
    pub parameters: Vec<String>,
    pub ellipsis: bool,
    pub signature: Option<String>,
}

impl DocMethod {
    pub(crate) fn target(&self, owner: &str) -> String {
        let mut parameters = self.parameters.join(", ");
        if self.ellipsis && parameters.ends_with("[]") {
            parameters.truncate(parameters.len() - 2);
            parameters.push_str("...");
        }
        format!("{owner}#{}({parameters})", self.name)
    }
}

pub trait DocLibrary {
    /// Require a proof from the configured SDK's class files.
    fn pure_platform_call(&self, method: &crate::ApiMethod) -> anyhow::Result<bool>;

    fn qualify(&self, unit: &rivo_syntax::Unit, name: &str) -> Option<String>;
    /// File visibility for relative links. Inline Javadoc links can
    /// additionally fall back to all sources in the project.
    fn source_visible(&self, file: u32) -> anyhow::Result<bool>;
    fn package(&self, name: &str) -> bool;
    fn comment(
        &self,
        owner: &str,
        method: Option<&DocMethod>,
    ) -> anyhow::Result<Option<DeclarationComment>>;
    fn declaration(&self, owner: &str) -> anyhow::Result<Option<Arc<DocClass>>>;
}
