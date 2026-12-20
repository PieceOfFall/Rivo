mod qualifiers;
use crate::{Diagnostic, Kind, Lang, Span, Symbol, Unit};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, MAX_FILE_BYTES};
use std::ops::ControlFlow;
use tree_sitter::{Node, ParseOptions, Parser, Tree};

pub fn syntax_tree(lang: Lang, src: &str, budget: &Budget) -> Result<Tree> {
    budget.check()?;
    ensure!(
        src.len() as u64 <= MAX_FILE_BYTES,
        "Source file exceeds size limit"
    );
    let first = parse_once(lang, src, budget)?;
    if first.root_node().has_error()
        && let Some(adjusted) = crate::recovery::retry(lang, src, &first, budget)?
        && let recovered = parse_once(lang, &adjusted, budget)?
        && !recovered.root_node().has_error()
    {
        return Ok(recovered);
    }
    if lang == Lang::Kotlin
        && let Some(corrected) = crate::kotlin_recovery::retry(&first, src, budget)?
    {
        return Ok(corrected);
    }
    Ok(first)
}
pub(super) fn parse_once(lang: Lang, src: &str, budget: &Budget) -> Result<Tree> {
    let mut parser = Parser::new();
    let language = match lang {
        Lang::Java => tree_sitter_java::LANGUAGE,
        Lang::Kotlin => tree_sitter_kotlin_ng::LANGUAGE,
    };
    parser.set_language(&language.into())?;
    let mut stop = |_: &tree_sitter::ParseState| {
        if budget.check().is_err() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let adjusted = match lang {
        Lang::Kotlin => crate::kotlin_recovery::lexer_input(src),
        Lang::Java => None,
    };
    let src = adjusted.as_deref().unwrap_or(src);
    let opts = ParseOptions::new().progress_callback(&mut stop);
    let tree = parser.parse_with_options(&mut |i, _| &src.as_bytes()[i..], None, Some(opts));
    budget.check()?;
    tree.context("Failed to parse source")
}

pub(crate) fn child<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    node.named_children(&mut node.walk())
        .find(|n| n.kind() == kind)
}
pub(crate) fn field<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    node.child_by_field_name(kind)
}
pub(crate) struct Extractor<'s> {
    pub src: &'s str,
    pub unit: Unit,
    pub references: bool,
    pub pending_doc: Option<(u32, u32, usize)>,
}
impl<'s> Extractor<'s> {
    pub fn text(&self, node: Node<'_>) -> &'s str {
        &self.src[node.byte_range()]
    }
    pub fn at(&self, node: Node<'_>) -> Span {
        let p = node.start_position();
        let byte = node.start_byte();
        let prefix = &self.src[byte - p.column..byte];
        Span {
            start: byte as u32,
            end: node.end_byte() as u32,
            line: (p.row + 1) as u32,
            column: (1 + prefix.encode_utf16().count()) as u32,
        }
    }
    pub fn symbol(&self, kind: Kind, node: Node<'_>, name: Node<'_>, owner: Option<u32>) -> Symbol {
        let (mut first, mut last) = (node, node);
        if self.unit.lang == Lang::Java && kind != Kind::Local {
            (first, last) = crate::java::ranges::bind(self.src, node, name);
        } else if let Some(prev) = node.prev_named_sibling()
            && matches!(
                prev.kind(),
                "block_comment" | "multiline_comment" | "line_comment"
            )
            && (self.text(prev).starts_with("/**") || self.text(prev).starts_with("///"))
        {
            first = prev;
            while self.text(first).starts_with("///")
                && let Some(line) = first.prev_named_sibling()
                && line.kind() == "line_comment"
                && self.text(line).starts_with("///")
            {
                first = line;
            }
        }
        let start = self.at(first);
        let end = last.end_position();
        let end_column = self.src[last.end_byte() - end.column..last.end_byte()]
            .encode_utf16()
            .count() as u32
            + 1;
        let declaration = crate::DeclarationRange {
            start_line: start.line,
            start_column: start.column,
            end_line: end.row as u32 + 1,
            end_column,
        };
        let doc_deprecated = self.unit.lang == Lang::Java
            && first.start_byte() < node.start_byte()
            && self.src[first.start_byte()..node.start_byte()].contains("@deprecated")
            && crate::javadoc::attached(&self.unit, self.src, node.start_byte(), None).is_some_and(
                |doc| crate::javadoc::block_tags(&doc).any(|tag| tag.name == "deprecated"),
            );
        Symbol {
            declaration,
            name: self.text(name).trim_matches('`').to_owned(),
            kind,
            at: self.at(name),
            extent: node.start_byte() as u32..node.end_byte() as u32,
            owner,
            ty: String::new(),
            params: vec![],
            type_params: vec![],
            parents: vec![],
            annotations: vec![],
            doc_deprecated,
            flags: vec![],
            value: Default::default(),
        }
    }
    pub fn add(&mut self, symbol: Symbol) -> u32 {
        let id = self.unit.symbols.len() as u32;
        // A declaration can own a leading doc comment even though the
        // comment was visited first. Dangling comments keep lexical scope.
        if let Some((line, column, first)) = self.pending_doc.take()
            && (
                symbol.declaration.start_line,
                symbol.declaration.start_column,
            ) == (line, column)
        {
            for site in &mut self.unit.doc_references[first..] {
                site.context = Some(id);
            }
        }
        self.unit.symbols.push(symbol);
        id
    }
}

enum View {
    Project,
    Mirror,
    Complete,
    Declarations,
    Callers,
}

pub fn parse(lang: Lang, source: &str, budget: &Budget) -> Result<Unit> {
    extract_unit(lang, source, budget, View::Complete)
}

/// Project snapshots (including overlays) own the cross-file inspection
/// data. General parsing, navigation and SDK views do not index clones.
pub fn parse_project(lang: Lang, source: &str, budget: &Budget) -> Result<Unit> {
    extract_unit(lang, source, budget, View::Project)
}

/// A transient Java caller view after method selection. Never put this
/// view in a project or declaration index used to locate a search target.
pub fn parse_call_source(source: &str, budget: &Budget) -> Result<Unit> {
    extract_unit(Lang::Java, source, budget, View::Callers)
}

/// SDK search needs only nonlocal owners, erased signatures and spans.
/// This view must not be used for resolving calls or binding a project.
pub fn parse_java_mirror(source: &str, budget: &Budget) -> Result<Unit> {
    budget.check()?;
    if source.len() as u64 <= MAX_FILE_BYTES
        && let Some(tree) = qualifiers::tree(source, None, budget)?
    {
        return extract_tree(Lang::Java, source, budget, View::Mirror, &tree);
    }
    extract_unit(Lang::Java, source, budget, View::Mirror)
}

/// Transient SDK qualifier view for a single method name.
pub fn parse_qualifier_source(source: &str, name: &str, budget: &Budget) -> Result<Unit> {
    budget.check()?;
    if source.len() as u64 <= MAX_FILE_BYTES
        && let Some(tree) = qualifiers::tree(source, Some(name), budget)?
    {
        return extract_tree(Lang::Java, source, budget, View::Callers, &tree);
    }
    parse_call_source(source, budget)
}

/// Equivalent to parsing a source file then calling Unit::discard_references.
/// Use only for declaration views. Attached sources used as callers need
/// the reference model from [parse_call_source].
pub fn parse_library(lang: Lang, source: &str, budget: &Budget) -> Result<Unit> {
    extract_unit(lang, source, budget, View::Declarations)
}

fn extract_unit(lang: Lang, source: &str, budget: &Budget, view: View) -> Result<Unit> {
    let tree = syntax_tree(lang, source, budget)?;
    extract_tree(lang, source, budget, view, &tree)
}

fn extract_tree(
    lang: Lang,
    source: &str,
    budget: &Budget,
    view: View,
    tree: &Tree,
) -> Result<Unit> {
    let references = !matches!(view, View::Declarations | View::Mirror);
    let unit = Unit {
        lang,
        hash: *blake3::hash(source.as_bytes()).as_bytes(),
        package: String::new(),
        container_annotations: Box::default(),
        module: None,
        imports: vec![],
        hidden_instance_members: false,
        binary_inners: Box::default(),
        binary_source: None,
        binary_version: None,
        binary_methods: Vec::new(),
        java_fragments: Box::default(),
        doc_references: Vec::new(),
        result_contexts: Vec::new(),
        method_arguments: Vec::new(),
        java_text: Vec::new(),
        owner_positions: if lang == Lang::Java && !matches!(view, View::Callers | View::Mirror) {
            crate::java::visits::index(tree.root_node(), source, budget)?
        } else {
            Box::default()
        },
        type_attrs: Default::default(),
        parameter_attrs: Default::default(),
        type_bounds: Default::default(),
        local_types: Vec::new(),
        pattern_scopes: Default::default(),
        anonymous_sites: Default::default(),
        symbols: vec![],
        functions: Default::default(),
        exceptions: Vec::new(),
        delegates: Vec::new(),
        lookups: Vec::new(),
        simple_bodies: Vec::new(),
        inferred_nullable: Vec::new(),
        negative_hex_initializers: Vec::new(),
        refs: vec![],
        diagnostics: vec![],
    };
    let mut extract = Extractor {
        src: source,
        unit,
        references,
        pending_doc: None,
    };
    // Keep the parent alongside the declaration scope. Asking Tree-sitter
    // for Node::parent() on every visit walks from the root each time.
    struct Scope<'a> {
        node: Node<'a>,
        owner: Option<u32>,
        fields: std::ops::Range<usize>,
    }
    let mut stack = Vec::<Scope<'_>>::new();
    let mut patterns = crate::java::patterns::Flow::default();
    let mut cursor = tree.walk();
    let mut fragments =
        (lang == Lang::Java && matches!(view, View::Project) && source.len() < 102_400)
            .then(crate::java::duplicates::Collector::default);
    let mut steps = 0;
    'walk: loop {
        let node = cursor.node();
        let owner = stack.last_mut().and_then(|parent| {
            if !parent.fields.is_empty()
                && node.kind() == "variable_declarator"
                && node.child_by_field_name("name").is_some()
            {
                parent.fields.next().map(|i| i as u32)
            } else {
                parent.owner
            }
        });
        steps += 1;
        if steps % 512 == 0 {
            budget.check()?
        }
        if (node.is_error() || node.is_missing())
            && extract.unit.diagnostics.len() < 256
            && !crate::recovery::empty_collection(lang, node, source)
        {
            let message = if node.is_missing() {
                format!("Missing {}", node.kind())
            } else {
                format!(
                    "Unexpected syntax near {}",
                    extract.text(node).chars().take(60).collect::<String>()
                )
            };
            let at = extract.at(node);
            extract.unit.diagnostics.push(Diagnostic { at, message });
        }
        if references
            && let Some(parent) = stack.last()
            && matches!(node.kind(), "identifier" | "type_identifier")
        {
            crate::uses::record(
                &mut extract,
                node,
                parent.node,
                owner,
                stack.iter().rev().skip(1).map(|ancestor| ancestor.node),
            );
        }
        if let Some(fragments) = &mut fragments
            && node.kind() == "method_declaration"
            && let Some(class) = owner.and_then(|id| extract.unit.symbols.get(id as usize))
            && class.kind.is_type()
        {
            fragments.method(node, &class.name, source, budget)?;
        }
        let before = extract.unit.symbols.len();
        let next = match lang {
            Lang::Java => crate::java::visit(
                &mut extract,
                node,
                owner,
                &mut patterns,
                stack.iter().rev().map(|p| p.node),
            ),
            Lang::Kotlin => crate::kotlin::visit(&mut extract, node, owner),
        };
        // A Java field declaration can contain multiple declarators.
        // Each initializer belongs to its field, even on a shared line.
        // Local declarations in executable blocks have no source mirror
        // for named members. Keep nested type bodies and field declarations.
        let skip_block =
            matches!(view, View::Mirror) && matches!(node.kind(), "block" | "constructor_body");
        if !skip_block && cursor.goto_first_child() {
            let fields = if lang == Lang::Java
                && matches!(node.kind(), "field_declaration" | "constant_declaration")
            {
                before..extract.unit.symbols.len()
            } else {
                0..0
            };
            stack.push(Scope {
                node,
                owner: next,
                fields,
            });
        } else if !next_sibling(&mut cursor, &mut stack) {
            break;
        }
        while !cursor.node().is_named() && !cursor.node().is_missing() {
            if !next_sibling(&mut cursor, &mut stack) {
                break 'walk;
            }
        }
    }

    fn next_sibling(cursor: &mut tree_sitter::TreeCursor<'_>, stack: &mut Vec<Scope<'_>>) -> bool {
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
            stack.pop();
        }
        true
    }

    patterns.finish(&mut extract.unit, budget)?;
    // A method reference is visited before any lambdas in its qualifier.
    extract
        .unit
        .functions
        .sort_unstable_by_key(|&(offset, _)| offset);
    extract.unit.functions.shrink_to_fit();
    extract.unit.result_contexts.shrink_to_fit();
    extract.unit.method_arguments.shrink_to_fit();
    if lang == Lang::Java && source.contains("\\u") {
        crate::java_identifiers::normalize(&mut extract.unit, budget)?;
    }
    if let Some(fragments) = fragments {
        extract.unit.java_fragments = fragments.finish();
    }
    Ok(extract.unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_project_index_owns_clone_fingerprints() -> Result<()> {
        let budget = Budget::seconds(10);
        let text = "class A { void go(int i) { if(i==0) return; for (int k=0;k<i;k++) {use(i);use(k);} } }";
        let mut project = parse_project(Lang::Java, text, &budget)?;
        let plain = parse(Lang::Java, text, &budget)?;
        assert!(!project.java_fragments.is_empty());
        assert!(plain.java_fragments.is_empty());
        assert!(parse_call_source(text, &budget)?.java_fragments.is_empty());
        project.java_fragments = Box::default();
        assert_eq!(format!("{project:?}"), format!("{plain:?}"));
        Ok(())
    }

    #[test]
    fn transient_callers_keep_every_fact_except_target_search_positions() -> Result<()> {
        let budget = Budget::seconds(10);
        let fields = (0..800).map(|i| format!("int x{i};\n")).collect::<String>();
        let text = format!(
            "class Wide {{ {fields} /** See {{@link #end}} */ void end(Object x) {{
                if (x instanceof String s) s.trim();
                Runnable r = () -> x.toString();
                new Object() {{ int n = x.hashCode(); }};
            }} }}"
        );
        let mut full = parse(Lang::Java, &text, &budget)?;
        let source = parse_call_source(&text, &budget)?;
        let last = full.symbols.iter().find(|s| s.name == "end").unwrap();
        assert!(full.owner_position(last.at.start).unwrap() >= crate::OWNER_VISIT_LIMIT);
        assert!(source.owner_positions.is_empty());
        full.owner_positions = Box::default();
        assert_eq!(format!("{source:?}"), format!("{full:?}"));
        Ok(())
    }
}
