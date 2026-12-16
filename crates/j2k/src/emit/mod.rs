//! Java syntax tree to Kotlin source. Unsupported constructs are rejected at
//! their original source location instead of being copied as if valid Kotlin.
mod accessors;
mod classes;
mod expression;
mod flow;
mod layout;
mod methods;
mod properties;
mod statements;
mod types;
use crate::hierarchy::{Dispatch, Layout};
use anyhow::{Context, Result, bail, ensure};
use rivo_core::Budget;
use rivo_syntax::{Lang, syntax_tree};
use tree_sitter::Node;

pub(super) struct Accessor {
    pub offset: u32,
    pub field: String,
    pub setter: bool,
    /// Kotlin generates JVM accessors for properties with restricted or
    /// custom setters. Existing Java calls must still go through these.
    pub jvm_field: bool,
}
pub(super) struct Converted {
    pub text: String,
    pub properties: Vec<Accessor>,
}
struct Writer<'a> {
    source: &'a str,
    budget: &'a Budget,
    fix: bool,
    layout: &'a Layout,
    setter_ends: &'a std::collections::BTreeSet<usize>,
    parameters: std::collections::BTreeMap<usize, flow::Parameter>,
    dispatch: std::collections::BTreeMap<usize, Dispatch>,
    depth: usize,
    output: Converted,
    imports: std::collections::BTreeSet<String>,
}
fn named(n: Node<'_>) -> Vec<Node<'_>> {
    n.named_children(&mut n.walk()).collect()
}
fn field<'a>(n: Node<'a>, name: &str) -> Result<Node<'a>> {
    n.child_by_field_name(name).with_context(|| {
        format!(
            "Missing {name} in {} on line {}",
            n.kind(),
            n.start_position().row + 1
        )
    })
}
fn child<'a>(n: Node<'a>, kind: &str) -> Option<Node<'a>> {
    n.named_children(&mut n.walk()).find(|c| c.kind() == kind)
}
fn modifier(n: Node<'_>, kind: &str) -> bool {
    child(n, "modifiers").is_some_and(|m| m.children(&mut m.walk()).any(|c| c.kind() == kind))
}
fn comment(n: Node<'_>) -> bool {
    matches!(n.kind(), "line_comment" | "block_comment")
}
fn first(n: Node<'_>) -> Result<Node<'_>> {
    n.named_child(0).with_context(|| {
        format!(
            "Missing child of {} on line {}",
            n.kind(),
            n.start_position().row + 1
        )
    })
}
fn unsupported<T>(n: Node<'_>) -> Result<T> {
    bail!(
        "Unsupported Java {} at line {}",
        n.kind(),
        n.start_position().row + 1
    )
}
pub(super) fn identifier(name: &str) -> String {
    if matches!(
        name,
        "as" | "break"
            | "class"
            | "continue"
            | "do"
            | "else"
            | "false"
            | "for"
            | "fun"
            | "if"
            | "in"
            | "interface"
            | "is"
            | "null"
            | "object"
            | "package"
            | "return"
            | "super"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typealias"
            | "typeof"
            | "val"
            | "var"
            | "when"
            | "while"
    ) || name.contains('$')
        || name.chars().all(|c| c == '_')
    {
        format!("\u{60}{name}\u{60}")
    } else {
        name.to_owned()
    }
}
fn qualified(path: &str) -> String {
    path.split('.')
        .map(identifier)
        .collect::<Vec<_>>()
        .join(".")
}

impl<'a> Writer<'a> {
    fn text(&self, n: Node<'_>) -> &'a str {
        &self.source[n.byte_range()]
    }
    fn name(&self, n: Node<'_>) -> Result<&'a str> {
        Ok(self.text(field(n, "name")?))
    }
    fn line(&mut self, s: impl AsRef<str>) {
        for line in s.as_ref().lines() {
            self.output.text.push_str(&"    ".repeat(self.depth));
            self.output.text.push_str(line.trim_end());
            self.output.text.push('\n');
        }
    }
    fn space(&mut self) {
        if !self.output.text.is_empty() && !self.output.text.ends_with("\n\n") {
            self.output.text.push('\n');
        }
    }
    fn file(&mut self, root: Node<'_>) -> Result<()> {
        let mut previous = "";
        let mut count = 0;
        let mut imports_at = 0;
        for n in named(root) {
            self.budget.check()?;
            if previous == "package_declaration"
                || (previous == "import_declaration" && n.kind() != "import_declaration")
            {
                self.space();
            }
            match n.kind() {
                "package_declaration" => {
                    self.line(format!("package {}", qualified(self.text(first(n)?))));
                    imports_at = self.output.text.len();
                }
                "import_declaration" => {
                    let path = self.text(first(n)?);
                    if types::implicit_import(path) {
                        continue;
                    }
                    let star = if child(n, "asterisk").is_some() {
                        ".*"
                    } else {
                        ""
                    };
                    self.line(format!("import {}{star}", qualified(path)));
                }
                _ if comment(n) => self.line(self.text(n)),
                "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration" => {
                    if count > 0 && !matches!(previous, "line_comment" | "block_comment") {
                        self.space()
                    }
                    self.class(n)?;
                    count += 1;
                }
                _ => return unsupported(n),
            }
            previous = n.kind();
        }
        ensure!(count != 0, "No convertible Java type in file");
        if !self.imports.is_empty() {
            let mut block = String::new();
            if imports_at != 0 {
                block.push('\n');
            }
            for import in &self.imports {
                block.push_str(&format!("import {import}\n"));
            }
            if imports_at == 0 {
                block.push('\n');
            }
            self.output.text.insert_str(imports_at, &block);
        }
        Ok(())
    }
}

pub(super) fn convert(
    source: &str,
    fix: bool,
    layout: &Layout,
    setter_ends: &std::collections::BTreeSet<usize>,
    budget: &Budget,
) -> Result<Converted> {
    let tree = syntax_tree(Lang::Java, source, budget)?;
    let root = tree.root_node();
    ensure!(!root.has_error(), "Java source contains syntax errors");
    let mut work = vec![(root, 0)];
    let mut comments = Vec::new();
    let mut count = 0;
    while let Some((node, depth)) = work.pop() {
        count += 1;
        if count % 256 == 0 {
            budget.check()?
        }
        ensure!(
            depth <= 96 && count <= 250_000,
            "Java source too complex to convert safely"
        );
        if comment(node) {
            comments.push(&source[node.byte_range()]);
        }
        work.extend(
            node.named_children(&mut node.walk())
                .map(|n| (n, depth + 1)),
        );
    }
    let mut writer = Writer {
        source,
        fix,
        layout,
        setter_ends,
        parameters: Default::default(),
        dispatch: Default::default(),
        budget,
        depth: 0,
        imports: Default::default(),
        output: Converted {
            text: String::new(),
            properties: vec![],
        },
    };
    writer.file(root)?;
    let mut start = 0;
    for c in comments.into_iter().rev() {
        let at = writer.output.text[start..]
            .find(c)
            .context("Cannot preserve an embedded Java comment without changing its scope")?;
        start += at + c.len();
    }
    Ok(writer.output)
}
