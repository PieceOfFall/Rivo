//! Bounded cross-file evidence for unused declarations. The local check for
//! unread parameters does not require a search for calls to their method.
use super::{REFERENCE_LIMIT, spring};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{Index, RefId, Resolver, Snapshot, SymbolId, WordIndex};
use rivo_syntax::{Kind, Symbol, UseKind};
use std::collections::HashSet;
use std::sync::Arc;

// IDEA's PsiSearchHelperImpl.isCheapEnoughToSearch defaults:
// ide.unused.symbol.calculation.maxFilesToSearchUsagesIn = 10
// ide.unused.symbol.calculation.maxFilesSizeToSearchUsagesIn = 524288
const PUBLIC_SEARCH_FILES: usize = 10;
const PUBLIC_SEARCH_BYTES: u64 = 524_288;

fn expensive(db: &Snapshot, s: &Symbol, refs: &[RefId]) -> bool {
    if refs.len() > REFERENCE_LIMIT {
        return true;
    }
    if s.kind != Kind::Method || !(s.has_flag("public") || s.has_flag("protected")) {
        return false;
    }
    let declarations = db.named(&s.name);
    if declarations.len() + refs.len() <= PUBLIC_SEARCH_FILES {
        return false;
    }
    if declarations.len() > REFERENCE_LIMIT {
        return true;
    }
    let mut files = HashSet::new();
    declarations
        .iter()
        .map(|d| d.file)
        .chain(refs.iter().map(|v| v.file))
        .any(|file| {
            !db.path(file).ends_with(".class")
                && files.insert(file)
                && files.len() > PUBLIC_SEARCH_FILES
        })
}

/// A lone constructor follows the class's reachability. A sole private
/// constructor can intentionally prohibit instantiation. For overloads the
/// actual invocation or constructor reference determines the signature.
pub(super) fn check_constructor(db: &Snapshot, id: SymbolId, unused_types: &HashSet<u32>) -> bool {
    let s = db.symbol(id);
    let constructors = db.named(&s.name);
    if constructors.len() > REFERENCE_LIMIT {
        return false;
    }
    let overloaded = constructors.iter().any(|&other| {
        other.file == id.file
            && other != id
            && db.symbol(other).kind == Kind::Constructor
            && db.symbol(other).owner == s.owner
    });
    overloaded
        || (!s.has_flag("private") && s.owner.is_some_and(|owner| unused_types.contains(&owner)))
}

fn possible_use(r: &mut Resolver<'_>, id: SymbolId, site: RefId, level: Option<u16>) -> bool {
    let db = r.db;
    let s = db.symbol(id);
    let v = db.reference(site);
    if s.kind == Kind::Constructor
        && db
            .unit(site.file)
            .constructor_reference_at(v.at.start)
            .is_some()
    {
        return r
            .constructor_reference(site)
            .is_none_or(|target| target == id);
    }
    match s.kind {
        Kind::Method
            if !matches!(
                v.kind,
                UseKind::Call | UseKind::MethodRef | UseKind::MethodLookup
            ) =>
        {
            return false;
        }
        Kind::Constructor
            if !matches!(
                v.kind,
                UseKind::New | UseKind::MethodRef | UseKind::ClassLookup
            ) =>
        {
            // Keep a potentially reflective use with no target information.
            return v.kind == UseKind::Value;
        }
        k if k.is_type()
            && !matches!(
                v.kind,
                UseKind::Type | UseKind::New | UseKind::Value | UseKind::ClassLookup
            ) =>
        {
            return false;
        }
        _ => {}
    }
    if matches!(v.kind, UseKind::MethodLookup | UseKind::ClassLookup) {
        return r.lookup_may_reference(
            site,
            db.owner_type(id)
                .filter(|_| s.kind == Kind::Constructor)
                .unwrap_or(id),
        );
    }
    // JLS 6.6.1 confines direct access to the enclosing top level type.
    // Nested classes share the same compilation unit. Reflective lookups
    // above and Spring accessors below can cross this boundary.
    if s.kind == Kind::Method && s.has_flag("private") && site.file != id.file {
        return false;
    }
    if s.kind.callable()
        && matches!(v.kind, UseKind::Call | UseKind::New)
        && v.args.len() != s.params.len()
        && !(s.params.last().is_some_and(|p| p.ty.ends_with("..."))
            && v.args.len() + 1 >= s.params.len())
    {
        return false;
    }
    if let Some(d) = r.definition(site) {
        return d.symbol == id
            || (s.kind == Kind::Method && r.overrides(d.symbol, id))
            || (s.kind.is_type()
                && db.symbol(d.symbol).kind == Kind::Constructor
                && db.owner_type(d.symbol) == Some(id));
    }
    // A resolved platform method is not an ambiguous project call.
    s.kind != Kind::Method || r.api_method(site, level).is_none()
}

/// JavaBeans `PropertyUtilBase.getPropertyName` for public non-static accessors.
fn accessor_property_name(s: &Symbol) -> Option<String> {
    if s.kind != Kind::Method || !s.has_flag("public") || s.has_flag("static") {
        return None;
    }
    let tail = if s.params.is_empty() {
        if let Some(rest) = s.name.strip_prefix("get")
            && !s.ty.is_empty()
            && s.ty != "void"
        {
            rest
        } else if let Some(rest) = s.name.strip_prefix("is")
            && matches!(s.ty.as_str(), "boolean" | "Boolean" | "java.lang.Boolean")
        {
            rest
        } else {
            return None;
        }
    } else if s.params.len() == 1 {
        s.name.strip_prefix("set")?
    } else {
        return None;
    };
    let mut chars = tail.chars();
    let first = chars.next()?;
    if !first.is_uppercase() {
        return None;
    }
    if chars.next().is_some_and(char::is_uppercase) {
        Some(tail.to_owned())
    } else {
        let mut out = String::with_capacity(tail.len());
        out.extend(first.to_lowercase());
        out.push_str(&tail[first.len_utf8()..]);
        Some(out)
    }
}

pub(super) struct WordCostCache<'a> {
    index: &'a Index,
    words: Option<Arc<WordIndex>>,
}

impl<'a> WordCostCache<'a> {
    pub(super) fn new(index: &'a Index) -> Self {
        Self { index, words: None }
    }
}

/// Search across all file types in the effective use scope. The caller
/// determines whether the file containing the declaration is eligible.
pub(super) fn word_too_many_occurrences(
    ignore_path: Option<&str>,
    allowed_dirs: Option<&[String]>,
    word: &str,
    cache: &mut WordCostCache<'_>,
    budget: &Budget,
) -> Result<bool> {
    let words = match &cache.words {
        Some(index) => index,
        None => cache.words.insert(cache.index.word_index(budget)?),
    };
    let mut files_count = 0usize;
    let mut total_bytes = 0u64;
    words.process_files(
        word,
        |path| {
            Some(path) != ignore_path
                && allowed_dirs.is_none_or(|dirs| dirs.iter().any(|dir| path.starts_with(dir)))
        },
        |len| {
            files_count += 1;
            total_bytes = total_bytes.saturating_add(len);
            files_count > PUBLIC_SEARCH_FILES || total_bytes >= PUBLIC_SEARCH_BYTES
        },
        budget,
    )
}

pub(super) fn unreferenced(
    r: &mut Resolver<'_>,
    id: SymbolId,
    level: Option<u16>,
    module_dirs: Option<&[String]>,
    word_expensive: &mut WordCostCache<'_>,
    budget: &Budget,
) -> Result<bool> {
    let db = r.db;
    let s = db.symbol(id);
    let refs = db.references_named(&s.name);
    if expensive(db, s, refs) {
        return Ok(false);
    }
    for (index, &site) in refs.iter().enumerate() {
        if index.is_multiple_of(64) {
            budget.check()?;
        }
        if possible_use(r, id, site, level) {
            return Ok(false);
        }
    }
    let containing_path = db.path(id.file);
    let owner_public = db
        .owner_type(id)
        .map_or(s.has_flag("public"), |o| db.symbol(o).has_flag("public"));
    let package_dirs = if !owner_public {
        containing_path
            .rsplit_once('/')
            .map(|(dir, _)| vec![format!("{dir}/")])
    } else {
        None
    };
    let member_scope = package_dirs.as_deref().or(module_dirs);
    // Mirrors `UnusedSymbolUtil.processUsages`: `isCheapEnoughToSearch` runs across
    // all files in `useScope` for any `public`/`protected` member name (not only Java
    // files), plus `PropertyUtilBase.getPropertyName` for public property accessors.
    if (s.has_flag("public") || s.has_flag("protected"))
        && matches!(s.kind, Kind::Method | Kind::Field | Kind::Constant)
        && word_too_many_occurrences(
            Some(containing_path),
            member_scope,
            &s.name,
            word_expensive,
            budget,
        )?
    {
        return Ok(false);
    }
    match s.kind {
        Kind::Method => {
            // Mirrors `UnusedSymbolUtil.processUsages`: `containingFile.getUseScope()`
            // is module-with-dependents scope for property-name searches.
            if let Some(prop) = accessor_property_name(s)
                && word_too_many_occurrences(
                    Some(containing_path),
                    module_dirs,
                    &prop,
                    word_expensive,
                    budget,
                )?
            {
                return Ok(false);
            }
            Ok(!spring::invoked(r, id, budget)?)
        }
        Kind::Constructor => Ok(r.delegated_by(id, budget)?.is_empty()),
        _ => Ok(true),
    }
}

/// Reuse the declaration's checked syntax tree, and at most the most recent
/// external caller. Reference postings for one file are contiguous.
pub(super) struct CallContexts<'a> {
    project: &'a Project,
    file: u32,
    text: &'a str,
    root: tree_sitter::Node<'a>,
    caller: Option<(u32, tree_sitter::Tree)>,
}

impl<'a> CallContexts<'a> {
    pub(super) fn new(
        project: &'a Project,
        file: u32,
        text: &'a str,
        root: tree_sitter::Node<'a>,
    ) -> Self {
        Self {
            project,
            file,
            text,
            root,
            caller: None,
        }
    }

    fn root_for(
        &mut self,
        db: &Snapshot,
        file: u32,
        budget: &Budget,
    ) -> Result<tree_sitter::Node<'_>> {
        if file == self.file {
            return Ok(self.root);
        }
        if self.caller.as_ref().is_none_or(|(id, _)| *id != file) {
            let source = db.files[file as usize].checked_text(self.project)?;
            let tree = rivo_syntax::syntax_tree(rivo_syntax::Lang::Java, &source, budget)?;
            self.caller = Some((file, tree));
        }
        Ok(self.caller.as_ref().unwrap().1.root_node())
    }
}

/// Mirrors IDEA's `UnusedReturnValueLocalInspection.checkMethod`: returns `true` if
/// `id` is a non-void, non-constructor method with no super method (`!MethodUtils.hasSuper`),
/// at least one resolved project caller (including calls to overriding implementations), and
/// every call site ignores the return value (standalone `expression_statement`).
pub(super) fn return_value_never_used(
    r: &mut Resolver<'_>,
    id: SymbolId,
    level: Option<u16>,
    module_dirs: Option<&[String]>,
    word_expensive: &mut WordCostCache<'_>,
    contexts: &mut CallContexts<'_>,
    budget: &Budget,
) -> Result<bool> {
    let db = r.db;
    let s = db.symbol(id);
    if s.kind != Kind::Method || s.ty.is_empty() || s.ty == "void" || s.has_flag("native") {
        return Ok(false);
    }
    // Skip methods annotated with `@CanIgnoreReturnValue` or framework annotations.
    if s.annotations.iter().any(|a| {
        let short = rivo_java::annotations::short(&a.name);
        short == "CanIgnoreReturnValue"
            || short == "Override"
            || short == "Bean"
            || short == "Test"
            || short.ends_with("Mapping")
    }) {
        return Ok(false);
    }
    let refs = db.references_named(&s.name);
    if refs.is_empty() || expensive(db, s, refs) {
        return Ok(false);
    }
    // Eliminate super methods and consumed results before consulting the word index.
    let same_name = db.named(&s.name);
    if same_name.len() > REFERENCE_LIMIT {
        return Ok(false);
    }
    let mut targets = vec![id];
    for &other in same_name {
        if other != id {
            if r.overrides(id, other) {
                return Ok(false);
            }
            if r.overrides(other, id) {
                targets.push(other);
            }
        }
    }
    let mut call_sites = Vec::new();
    let mut unresolved_sites = Vec::new();
    for (index, &site) in refs.iter().enumerate() {
        if index.is_multiple_of(64) {
            budget.check()?;
        }
        let v = db.reference(site);
        if !matches!(
            v.kind,
            UseKind::Call | UseKind::MethodRef | UseKind::MethodLookup
        ) {
            continue;
        }
        if matches!(v.kind, UseKind::MethodRef | UseKind::MethodLookup) {
            if targets.iter().any(|&t| possible_use(r, t, site, level)) {
                return Ok(false);
            }
            continue;
        }
        if s.has_flag("private") && site.file != id.file {
            continue;
        }
        if v.args.len() != s.params.len()
            && !(s.params.last().is_some_and(|p| p.ty.ends_with("..."))
                && v.args.len() + 1 >= s.params.len())
        {
            continue;
        }
        if let Some(d) = r.definition(site) {
            if targets.contains(&d.symbol) {
                call_sites.push(site);
            }
        } else if r.api_method(site, level).is_none() {
            // Unresolved call with matching name and arity: still safe if it is
            // also in a void context (`expression_statement`), otherwise bail out.
            unresolved_sites.push(site);
        }
    }
    if call_sites.is_empty() {
        return Ok(false);
    }
    // Verify EVERY resolved (and potentially matching unresolved) call site is in a void
    // context (`expression_statement` directly containing the `method_invocation`,
    // matching `ExpressionUtils.isVoidContext`).
    for site in call_sites.into_iter().chain(unresolved_sites) {
        budget.check()?;
        let span = db.reference(site).at;
        let Some(node) = contexts
            .root_for(db, site.file, budget)?
            .named_descendant_for_byte_range(span.start as usize, span.end as usize)
        else {
            return Ok(false);
        };
        let Some(inv) = node.parent().filter(|p| p.kind() == "method_invocation") else {
            return Ok(false);
        };
        if !inv
            .parent()
            .is_some_and(|p| p.kind() == "expression_statement")
        {
            return Ok(false);
        }
    }
    // Mirrors IDEA's `UnusedReturnValueLocalInspection.checkMethod`: Javadoc `{@link #name(...)}`
    // / `@see #name(...)` references to this overload are non-`PsiReferenceExpression` usages
    // in `UnusedSymbolUtil.processUsages`, causing the inspection callback to return `false`.
    if has_javadoc_overload_link(contexts.text, s) {
        return Ok(false);
    }
    Ok(!((s.has_flag("public") || s.has_flag("protected"))
        && word_too_many_occurrences(None, module_dirs, &s.name, word_expensive, budget)?))
}

fn has_javadoc_overload_link(src: &str, s: &Symbol) -> bool {
    let needle = format!("#{}(", s.name);
    if !src.contains(&needle) {
        return false;
    }
    let expected_params: Vec<&str> = s
        .params
        .iter()
        .map(|p| {
            let raw = p.ty.split('<').next().unwrap_or(&p.ty).trim();
            raw.rsplit('.').next().unwrap_or(raw)
        })
        .collect();
    let mut cursor = 0;
    while let Some(rel) = src[cursor..].find(&needle) {
        let after = cursor + rel + needle.len();
        cursor = after;
        let Some(close) = src[after..].find(')') else {
            break;
        };
        let raw_args = src[after..after + close].trim();
        let link_params: Vec<&str> = if raw_args.is_empty() {
            Vec::new()
        } else {
            raw_args
                .split(',')
                .map(|part| {
                    let t = part.split_whitespace().next().unwrap_or("").trim();
                    let t = t.split('<').next().unwrap_or(t);
                    t.rsplit('.').next().unwrap_or(t)
                })
                .collect()
        };
        if link_params == expected_params {
            return true;
        }
    }
    false
}
