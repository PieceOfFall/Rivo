use crate::{Collector, Severity, unnecessary_imports};
use anyhow::Result;
use rivo_core::Position;
use rivo_java::{RefId, Resolver, Snapshot, SymbolId};
use rivo_syntax::{Kind, Lang, Span, UseKind, expression, syntax_tree};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use tree_sitter::Node;

pub(super) fn unparen(mut value: Node<'_>) -> Node<'_> {
    while value.kind() == "parenthesized_expression" {
        let Some(inner) = crate::flow::children(value).next() else {
            break;
        };
        value = inner;
    }
    value
}

/// A qualified, parameterized type can correspond to several references.
/// Only its terminal name is tagged as a constructor.
pub(super) fn constructor(db: &Snapshot, file: u32, ty: Node<'_>) -> Option<RefId> {
    let refs = &db.unit(file).refs;
    let first = refs.partition_point(|r| r.at.start < ty.start_byte() as u32);
    let i = refs[first..]
        .iter()
        .take_while(|r| r.at.end <= ty.end_byte() as u32)
        .position(|r| r.kind == UseKind::New)?;
    Some(RefId {
        file,
        local: (first + i) as u32,
    })
}

fn mismatch(r: &Resolver<'_>, id: SymbolId, from: &str, to: &str) -> String {
    let from = r.java_type_text(id, from);
    let to = r.java_type_text(id, to);
    format!("Incompatible types. Found: '{from}', required: '{to}'")
}

pub(super) fn expression_anchor(node: Node<'_>) -> usize {
    match node.kind() {
        "method_invocation" => node.child_by_field_name("name"),
        "field_access" => node.child_by_field_name("field"),
        "array_creation_expression" | "object_creation_expression" => {
            node.child_by_field_name("type").filter(|ty| {
                !matches!(
                    ty.kind(),
                    "integral_type" | "floating_point_type" | "boolean_type"
                )
            })
        }
        _ => None,
    }
    .unwrap_or(node)
    .start_byte()
}

pub(super) fn position(at: Span) -> Position {
    Position {
        line: at.line as usize,
        column: at.column as usize,
    }
}
impl Collector<'_> {
    pub(super) fn source(
        &mut self,
        db: &Snapshot,
        file: u32,
        text: &str,
        level: Option<u16>,
        project_files: usize,
        classpath: &rivo_classpath::CheckClasspath,
    ) -> Result<()> {
        let unit = db.unit(file);
        for d in &unit.diagnostics {
            self.add(position(d.at), Severity::Error, None, d.message.clone());
        }
        if !unit.diagnostics.is_empty() {
            return Ok(());
        }
        let tree = (unit.lang == Lang::Java)
            .then(|| syntax_tree(unit.lang, text, self.budget))
            .transpose()?;
        let mut resolver = Resolver::new(db);
        if let Some(tree) = &tree {
            self.suppressions = Some(crate::suppression::Scopes::collect(
                tree,
                text,
                &mut resolver,
                file,
                classpath,
                self,
            )?);
        }
        for (index, description) in unnecessary_imports(unit, text) {
            let import = &unit.imports[index];
            let mut at = position(import.at);
            if let Ok(line) = self.lines.line(at.line)
                && let Some(start) = line.find("import ")
            {
                at.column = 1 + line[..start].encode_utf16().count();
            }
            self.add(
                at,
                Severity::Warning,
                Some("UnusedImport"),
                description.into(),
            );
        }
        let mut defined = crate::declarations::Declarations::default();
        let refs = unit
            .refs
            .iter()
            .map(|r| r.name.as_str())
            .collect::<HashSet<_>>();
        for (n, s) in unit.symbols.iter().enumerate() {
            if n % 128 == 0 {
                self.budget.check()?;
            }
            let id = SymbolId {
                file,
                local: n as u32,
            };
            let at = position(s.at);
            if s.kind == Kind::Local && unit.is_pattern_variable(id.local) {
                if let Some(tree) = &tree {
                    crate::variables::pattern(self, &mut resolver, id, tree.root_node())?;
                }
                continue;
            }
            if unit.lang == Lang::Java
                && s.kind.is_type()
                && s.owner.is_none()
                && s.has_flag("public")
                && Path::new(db.path(file))
                    .file_stem()
                    .is_some_and(|name| name != s.name.as_str())
            {
                self.add(
                    at,
                    Severity::Error,
                    None,
                    format!(
                        "Public type '{}' must be declared in a file named '{}.java'",
                        s.name, s.name
                    ),
                );
            }
            if unit.lang == Lang::Java
                && level.is_some_and(|v| v < 25)
                && s.kind == Kind::Method
                && s.name == "main"
                && !rivo_syntax::is_main(s, Lang::Java, level)
                && !self.suppressed(s.at.start as usize, "ConfusingMainMethod")
            {
                self.add(
                    at,
                    Severity::Warning,
                    Some("ConfusingMainMethod"),
                    "Method 'main()' does not have signature 'public static void main(String[])'"
                        .into(),
                );
            }
            if s.kind != Kind::Local {
                defined.check(
                    self,
                    &resolver,
                    tree.as_ref().map(tree_sitter::Tree::root_node),
                    id,
                    text,
                )?;
            }
            let mut params = HashMap::new();
            for p in &s.params {
                if let Some(first) = params.insert(&p.name, p.at) {
                    if unit.lang == Lang::Java {
                        for at in [first, p.at] {
                            self.add(
                                position(at),
                                Severity::Error,
                                None,
                                format!("Variable '{}' is already defined in the scope", p.name),
                            );
                        }
                    } else {
                        self.add(
                            position(p.at),
                            Severity::Error,
                            None,
                            format!("Parameter '{}' is already defined", p.name),
                        );
                    }
                }
            }
            if (s.kind == Kind::Local
                || (unit.lang != Lang::Java
                    && s.kind == Kind::Field
                    && s.has_flag("private")
                    && s.annotations.is_empty()))
                // Functional inputs have a fixed arity even when the body ignores one.
                && !matches!(s.value, rivo_syntax::Expr::LambdaInput(..))
                && !refs.contains(s.name.as_str())
                && !tree
                    .as_ref()
                    .and_then(|t| crate::declarations::declaration(t.root_node(), s))
                    .is_some_and(|d| {
                        d.kind() == "catch_formal_parameter"
                            || crate::declarations::flow_local(d)
                            || self.suppressed(s.at.start as usize, "unused")
                    })
                && s.name != "_"
                && !s.name.starts_with("ignored")
                && s.name != "serialVersionUID"
                && s.annotated("SuppressWarnings").is_none()
                && db
                    .owner_type(id)
                    .is_none_or(|c| db.symbol(c).annotations.is_empty())
            {
                let is_foreach = unit.lang == Lang::Java
                    && tree
                        .as_ref()
                        .and_then(|t| crate::declarations::declaration(t.root_node(), s))
                        .is_some_and(|d| d.kind() == "enhanced_for_statement");
                self.add(
                    at,
                    Severity::Warning,
                    Some("unused"),
                    if unit.lang == Lang::Java {
                        let label = if is_foreach { "Parameter" } else { "Variable" };
                        format!("{label} '{}' is never used", s.name)
                    } else {
                        format!("'{}' is never used", s.name)
                    },
                );
            }
            if unit.lang == Lang::Java
                && matches!(s.kind, Kind::Field | Kind::Local | Kind::Constant)
                && let Some((from, to)) = resolver.assignment_mismatch(id, &s.ty, &s.value)
            {
                let value = tree
                    .as_ref()
                    .and_then(|tree| {
                        tree.root_node()
                            .descendant_for_byte_range(s.at.start as usize, s.at.end as usize)
                    })
                    .and_then(|id| id.parent())
                    .and_then(|d| d.child_by_field_name("value"));
                let anchor = value
                    .map(|expr| self.lines.position(expression_anchor(expr)))
                    .transpose()?
                    .unwrap_or(at);
                self.add(
                    anchor,
                    Severity::Error,
                    None,
                    mismatch(&resolver, id, &from, &to),
                );
            }
        }
        if let Some(tree) = tree {
            self.library_usage(&mut resolver, file, tree.root_node(), project_files)?;
            self.runtime_references(
                &mut resolver,
                file,
                tree.root_node(),
                project_files,
                classpath,
            )?;
            self.check_tree(&mut resolver, classpath, file, text, level, &tree)?;
            crate::nullability::check_overrides(
                self,
                &resolver,
                classpath,
                file,
                tree.root_node(),
                text,
            )?;
            crate::style::boolean::check(self, &mut resolver, file, tree.root_node(), text)?;
            if self
                .profile
                .level(crate::style::regexp::RULE, Severity::Warning)
                .is_some_and(|s| s >= self.minimum)
            {
                crate::style::regexp::check_file(self, tree.root_node(), text)?;
            }
            if text.contains("\\u")
                && self
                    .profile
                    .level(crate::style::unicode::RULE, Severity::Warning)
                    .is_some_and(|s| s >= self.minimum)
            {
                crate::style::unicode::check_file(self, text)?;
            }
            crate::spring::inspect(self, &resolver, classpath, file, text)?;
            self.unused_declarations(
                &mut resolver,
                classpath,
                file,
                level,
                tree.root_node(),
                text,
            )?;
        }
        Ok(())
    }

    fn assignment(
        &mut self,
        r: &mut Resolver<'_>,
        file: u32,
        node: Node<'_>,
        text: &str,
    ) -> Result<()> {
        if node
            .child_by_field_name("operator")
            .is_none_or(|op| op.kind() != "=")
        {
            return Ok(());
        }
        let Some(left) = node.child_by_field_name("left") else {
            return Ok(());
        };
        let id = match left.kind() {
            "identifier" => Some(left),
            "field_access" => left.child_by_field_name("field"),
            _ => None,
        };
        if let Some(reference) = id.and_then(|id| r.db.reference_at(file, id.start_byte() as u32))
            && let Some(local) = r.db.reference(reference).owner()
            && let Some(expected) = r.inferred_type(reference)
        {
            let context = SymbolId { file, local };
            let rhs = expression(Lang::Java, text, node.child_by_field_name("right"));
            if let Some((from, to)) = r.assignment_mismatch(context, &expected, &rhs) {
                let at = self.lines.position(node.start_byte())?;
                self.add(at, Severity::Error, None, mismatch(r, context, &from, &to));
            }
        }
        Ok(())
    }

    fn check_tree(
        &mut self,
        r: &mut Resolver<'_>,
        classpath: &rivo_classpath::CheckClasspath,
        file: u32,
        text: &str,
        level: Option<u16>,
        tree: &tree_sitter::Tree,
    ) -> Result<()> {
        let root = tree.root_node();
        let unit = r.db.unit(file);
        let results = self.result_check_enabled();
        let containers = crate::containers::enabled(self);
        let mut style = crate::style::Checks::new(self, text, level, r, classpath, file, tree);
        let level = level.filter(|&v| v < crate::language::LATEST_FEATURE);
        let console = crate::console::enabled(self) && text.contains("print");
        let mut stack = vec![(root, None, None)];
        let mut steps = 0;
        while let Some((node, mut method, parent_op)) = stack.pop() {
            if steps % 512 == 0 {
                self.budget.check()?;
            }
            steps += 1;
            let kind = node.kind();
            let mut operation = None;
            if let Some(checks) = &mut style {
                if kind == "binary_expression" {
                    operation = checks.bitwise_operator(node);
                }
                let group = operation.filter(|op| Some(*op) != parent_op);
                checks.visit(self, r, classpath, file, node, kind, text, group)?;
            }
            if let Some(v) = level {
                self.feature(r.db, node, kind, text, v)?;
            }
            if matches!(
                kind,
                "method_declaration"
                    | "constructor_declaration"
                    | "compact_constructor_declaration"
            ) {
                method = node
                    .child_by_field_name("name")
                    .and_then(|n| r.db.target(file, n.start_byte() as u32).ok())
                    .map(|d| d.symbol);
                let abrupt_finally =
                    crate::flow::check(self, node, text, r.db, classpath, file, method)?;
                if let Some(owner) = method {
                    crate::exceptions::check(self, r, owner, node, text, &abrupt_finally)?;
                }
            }
            match kind {
                "class_declaration"
                | "interface_declaration"
                | "record_declaration"
                | "enum_declaration" => {
                    if let Some(owner) = node
                        .child_by_field_name("name")
                        .and_then(|n| r.db.target(file, n.start_byte() as u32).ok())
                    {
                        crate::exceptions::check(self, r, owner.symbol, node, text, &[])?;
                    }
                }
                "variable_declarator" if containers => {
                    crate::containers::local(self, r, file, node, text)?;
                }
                "method_invocation" => {
                    if containers {
                        crate::containers::check(self, r, file, node, text)?;
                    }
                    if console {
                        self.console(r, file, node, text)?;
                    }
                    if results {
                        self.discarded_result(r, file, root, node, text)?;
                    }
                }
                "lambda_expression" | "constructor_declaration" | "class_body" => method = None,
                "cast_expression" => {
                    if let (Some(checks), Some(id)) = (&style, method) {
                        checks.cast(self, r, id, node, text)?;
                    }
                }
                "assignment_expression" => self.assignment(r, file, node, text)?,
                "if_statement" | "while_statement" | "do_statement" | "for_statement" => {
                    if let Some(id) = method
                        && let Some(cond) = crate::flow::condition(node)
                        && let Some((from, to)) = r.assignment_mismatch(
                            id,
                            "boolean",
                            &expression(unit.lang, text, Some(cond)),
                        )
                    {
                        let at = self.lines.position(cond.start_byte())?;
                        self.add(at, Severity::Error, None, mismatch(r, id, &from, &to));
                    }
                }
                "return_statement" => {
                    // A lambda clears the enclosing method. Only its method
                    // assignment check is inapplicable: the expression still
                    // has independent type, call and style inspections.
                    if let Some(id) = method {
                        let expected = &r.db.symbol(id).ty;
                        if expected != "void"
                            && let Some(expr) = node
                                .named_children(&mut node.walk())
                                .find(|n| !matches!(n.kind(), "line_comment" | "block_comment"))
                            && let Some((from, to)) = r.assignment_mismatch(
                                id,
                                expected,
                                &expression(unit.lang, text, Some(expr)),
                            )
                        {
                            let at = self.lines.position(expression_anchor(expr))?;
                            self.add(at, Severity::Error, None, mismatch(r, id, &from, &to));
                        }
                    }
                }
                _ => {}
            }
            // Only a direct left child can extend this polyadic expression.
            // Pass the operator down that edge instead of walking from the
            // root for every binary node to rediscover its parent.
            let left = operation.and_then(|_| node.child_by_field_name("left"));
            let inherited = |child| operation.filter(|_| left == Some(child));
            // TreeCursor creation allocates a native traversal stack.
            // Most tokens have zero or one named child.
            match node.named_child_count() {
                0 => {}
                1 => {
                    if let Some(child) = node.named_child(0) {
                        stack.push((child, method, inherited(child)));
                    }
                }
                _ => stack.extend(
                    node.named_children(&mut node.walk())
                        .map(|kid| (kid, method, inherited(kid))),
                ),
            }
        }
        Ok(())
    }
}

pub(super) use rivo_syntax::switch_statement;
