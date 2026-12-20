//! Java snippets live in a separate PSI file. Bind them in an isolated
//! source view with the package, imports and lexical class of their host.
//! Do not publish example declarations or calls to the project index.
mod calls;
use super::Resolver;
use crate::{RefId, Snapshot, SymbolId};
use anyhow::Result;
pub use calls::{SnippetCaller, SnippetCalls};
use parking_lot::Mutex;
use rivo_core::Budget;
use rivo_syntax::{Expr, Kind, Lang, UseKind, javadoc::DocReference};
use std::{collections::HashMap, ops::Range, sync::Arc};

const MAX_EXAMPLES: usize = 512;
const MAX_TARGETS: usize = 128;

type ResolvedExamples = HashMap<(u32, u32), Arc<[SymbolId]>>;

#[derive(Default)]
pub(super) struct InjectedCache(Mutex<ResolvedExamples>);

/// The shell parser commits whole top-level entries. A recovered expression
/// is still an entry, while an invalid declaration rolls back as a unit.
/// Method bodies are lazy code blocks during the declaration pass.
fn accepted_entry(entry: tree_sitter::Node<'_>, budget: &Budget) -> Result<bool> {
    if !entry.has_error() || entry.kind() == "expression_statement" {
        return Ok(true);
    }
    let mut cursor = entry.walk();
    let mut steps = 0usize;
    loop {
        let node = cursor.node();
        if node.is_error() || node.is_missing() {
            return Ok(false);
        }
        steps += 1;
        if steps.is_multiple_of(256) {
            budget.check()?;
        }
        if node.has_error()
            && !matches!(node.kind(), "block" | "constructor_body")
            && cursor.goto_first_child()
        {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Ok(true);
            }
        }
    }
}

/// Disjoint source intervals. Imports precede the synthetic class in
/// the parser, while documentation must use their original positions.
#[derive(Default)]
pub(crate) struct Offsets {
    segments: Vec<(Range<usize>, usize)>,
    /// Only declarations physically inside this fragment have a mappable span.
    pub(crate) inherited_imports: usize,
}

impl Offsets {
    fn contiguous(range: Range<usize>) -> Self {
        Self {
            segments: vec![(range, 0)],
            ..Self::default()
        }
    }

    fn add(&mut self, start: usize, original: Range<usize>) {
        if !original.is_empty() {
            self.segments
                .push((start..start + original.len(), original.start));
        }
    }

    pub(crate) fn original(&self, at: Range<usize>) -> Option<Range<usize>> {
        let i = self
            .segments
            .partition_point(|(range, _)| range.end <= at.start);
        let (segment, offset) = self.segments.get(i)?;
        if at.start < segment.start || at.end > segment.end {
            return None;
        }
        Some(offset + at.start - segment.start..offset + at.end - segment.start)
    }
}

const PREFIX: &str = "\nclass Fragment { void example() {\n";
/// Keep the common, well-formed statement list on a single grammar pass.
/// On recovery the method wrapper can hide a broken top-level declaration
/// or an import, so classify entries in the original unwrapped program.
fn shell_unit(text: &str, budget: &Budget) -> Result<(rivo_syntax::Unit, Offsets)> {
    let wrap = |imports: &str, body: &str| {
        let source = format!("{imports}{PREFIX}{body}\n}} }}");
        rivo_syntax::parse(Lang::Java, &source, budget)
    };
    let unit = wrap("", text)?;
    let original = || Offsets::contiguous(PREFIX.len()..PREFIX.len() + text.len());
    if unit.diagnostics.is_empty() {
        return Ok((unit, original()));
    }
    let program = rivo_syntax::syntax_tree(Lang::Java, text, budget)?;
    let mut end = text.len();
    let mut imports = String::new();
    let mut statements = String::new();
    let mut offsets = Offsets::default();
    let mut body_offsets = Offsets::default();
    let mut start = 0;
    for (i, entry) in program
        .root_node()
        .named_children(&mut program.walk())
        .enumerate()
    {
        if i.is_multiple_of(128) {
            budget.check()?;
        }
        if !accepted_entry(entry, budget)? {
            end = entry.start_byte();
            break;
        }
        if entry.kind() == "import_declaration" {
            offsets.add(imports.len(), entry.byte_range());
            body_offsets.add(statements.len(), start..entry.start_byte());
            statements.push_str(&text[start..entry.start_byte()]);
            statements.push('\n');
            imports.push_str(&text[entry.byte_range()]);
            imports.push('\n');
            start = entry.end_byte();
        }
    }
    if imports.is_empty() && end == text.len() {
        return Ok((unit, original()));
    }
    body_offsets.add(statements.len(), start..end);
    statements.push_str(&text[start..end]);
    let prefix = imports.len() + PREFIX.len();
    for (range, offset) in body_offsets.segments {
        offsets.add(prefix + range.start, offset..offset + range.len());
    }
    Ok((wrap(&imports, &statements)?, offsets))
}

impl Resolver<'_> {
    pub(super) fn snippet_uses(
        &self,
        file: u32,
        reference: &DocReference,
        target: SymbolId,
        budget: &Budget,
    ) -> Result<bool> {
        let cache = &self.db.resolution.injected.0;
        let key = (file, reference.start);
        let matches = |id: &SymbolId| *id == target || self.overrides(*id, target);
        let cached = cache.lock().get(&key).cloned();
        if let Some(ids) = cached {
            return Ok(ids.iter().any(matches));
        }
        let ids = self.snippet_targets(file, reference, budget)?;
        let used = ids.iter().any(matches);
        if ids.len() <= MAX_TARGETS {
            let mut state = cache.lock();
            if state.len() < MAX_EXAMPLES {
                state.insert(key, ids.into());
            }
        }
        Ok(used)
    }

    pub(crate) fn snippet_view(
        &self,
        file: u32,
        context: Option<u32>,
        text: &str,
        external: bool,
        budget: &Budget,
    ) -> Result<Option<(Snapshot, u32, Offsets)>> {
        if external {
            let unit = rivo_syntax::parse(Lang::Java, text, budget)?;
            let (view, fragment) = self.db.with_injection(file, unit, budget)?;
            return Ok(Some((view, fragment, Offsets::contiguous(0..text.len()))));
        }
        let host = self.db.unit(file);
        let (mut unit, mut offsets) = shell_unit(text, budget)?;
        if unit.symbols.first().is_none_or(|s| s.kind != Kind::Class) {
            return Ok(None);
        }
        unit.package = host.package.clone();
        offsets.inherited_imports = host.imports.len();
        let mut imports = host.imports.clone();
        imports.append(&mut unit.imports);
        unit.imports = imports;
        if let Some(scope) = host.enclosing_type(context) {
            let fqn = host.fqn(scope);
            unit.symbols[0].name = fqn
                .strip_prefix(&format!("{}.", host.package))
                .unwrap_or(&fqn)
                .to_owned();
            unit.symbols[0].type_params = host.symbols[scope].type_params.clone();
        }
        let (view, fragment) = self.db.with_injection(file, unit, budget)?;
        Ok(Some((view, fragment, offsets)))
    }

    pub(crate) fn snippet_definition(&mut self, site: RefId) -> Option<SymbolId> {
        let binding = self.resolve(site);
        if let Some(def) = binding.navigation() {
            return Some(def.symbol);
        }
        if self.db.reference(site).kind == UseKind::Call && binding.ambiguous.is_empty() {
            return self.unique_method(site);
        }
        None
    }

    fn snippet_targets(
        &self,
        file: u32,
        reference: &DocReference,
        budget: &Budget,
    ) -> Result<Vec<SymbolId>> {
        let Some((view, fragment, _)) =
            self.snippet_view(file, reference.context, &reference.text, false, budget)?
        else {
            return Ok(Vec::new());
        };
        let mut resolver = Resolver::new(&view);
        let mut targets = Vec::new();
        for index in 0..view.unit(fragment).refs.len() {
            if index.is_multiple_of(64) {
                budget.check()?;
            }
            let site = RefId {
                file: fragment,
                local: index as u32,
            };
            let Some(id) = resolver.snippet_definition(site) else {
                continue;
            };
            if id.file != fragment {
                targets.push(id);
                if view.symbol(id).kind == Kind::Constructor
                    && let Some(owner) = view.owner_type(id)
                {
                    targets.push(owner);
                }
            }
        }
        targets.sort_unstable();
        targets.dedup();
        Ok(targets)
    }

    /// JavaMethodsConflictResolver returns a sole candidate before it tests
    /// arity. This is a navigation reference, not proof of a legal invocation.
    fn unique_method(&mut self, site: RefId) -> Option<SymbolId> {
        let reference = self.db.reference(site);
        let ty = if reference.receiver == Expr::Unqualified {
            self.expr_ty(site.file, reference.owner(), &Expr::This)
        } else {
            self.receiver(site.file, reference)
        };
        let named = self.db.named(&reference.name);
        let mut target = None;
        for (owner, _, level) in self.lineage(&ty) {
            let first = named.partition_point(|id| id.file < owner.file);
            for &id in named[first..].iter().take_while(|id| id.file == owner.file) {
                let s = self.db.symbol(id);
                if s.kind == Kind::Method
                    && s.owner == Some(owner.local)
                    && !(level > 0 && s.has_flag("private"))
                {
                    if target.is_some_and(|other| self.overrides(other, id)) {
                        continue;
                    }
                    if target.replace(id).is_some() {
                        return None;
                    }
                }
            }
        }
        target
    }
}
