//! Bounded cross-file evidence for unused declarations. The local check for
//! unread parameters does not require a search for calls to their method.
use super::{REFERENCE_LIMIT, spring};
use anyhow::Result;
use rivo_core::{Budget, Project, slash};
use rivo_java::{RefId, Resolver, Snapshot, SymbolId};
use rivo_syntax::{Kind, Symbol, UseKind};
use std::collections::{HashMap, HashSet};

// IDEA's PsiSearchHelperImpl.isCheapEnoughToSearch defaults:
// ide.unused.symbol.calculation.maxFilesToSearchUsagesIn = 10
// ide.unused.symbol.calculation.maxFilesSizeToSearchUsagesIn = 524288
const PUBLIC_SEARCH_FILES: usize = 10;
const PUBLIC_SEARCH_BYTES: u64 = 524_288;
const MAX_SCANNED_FILE_BYTES: u64 = 4 * 1024 * 1024;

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

fn contains_word(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut start = 0;
    while start + needle.len() <= haystack.len() {
        let Some(pos) = haystack[start..]
            .windows(needle.len())
            .position(|w| w == needle)
        else {
            return false;
        };
        let at = start + pos;
        let left_ok = at == 0 || !is_word(haystack[at - 1]);
        let right_ok = at + needle.len() == haystack.len() || !is_word(haystack[at + needle.len()]);
        if left_ok && right_ok {
            return true;
        }
        start = at + 1;
    }
    false
}

pub(super) type WordCostCache = HashMap<(Option<Vec<String>>, Option<String>, String), bool>;

/// Mirrors `UnusedSymbolUtil.processUsages` + `PsiSearchHelperImpl.isCheapEnoughToSearch`:
/// counts project files inside `useScope` (`allowed_dirs` = `moduleWithDependentsScope`
/// or package dir, excluding `ignore_path` when set) containing `word` as a whole word;
/// stops at >10 files or >=512 KiB.
pub(super) fn word_too_many_occurrences(
    project: &Project,
    ignore_path: Option<&str>,
    allowed_dirs: Option<&[String]>,
    word: &str,
    cache: &mut WordCostCache,
    budget: &Budget,
) -> Result<bool> {
    let key = (
        allowed_dirs.map(|d| d.to_vec()),
        ignore_path.map(str::to_owned),
        word.to_owned(),
    );
    if let Some(&cached) = cache.get(&key) {
        return Ok(cached);
    }
    let needle = word.as_bytes();
    let mut files_count = 0usize;
    let mut total_bytes = 0u64;
    let mut too_many = false;
    for (idx, entry) in project.walk(false).enumerate() {
        if idx % 32 == 0 {
            budget.check()?;
        }
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(project.root()) else {
            continue;
        };
        let rel_slash = slash(rel);
        if ignore_path.is_some_and(|p| rel_slash == p)
            || rel_slash.starts_with(".idea/")
            || rel_slash.starts_with(".git/")
            || rel_slash.contains("/target/")
            || rel_slash.starts_with("target/")
            || rel_slash.contains("/build/")
            || rel_slash.starts_with("build/")
        {
            continue;
        }
        if let Some(dirs) = allowed_dirs
            && !dirs.iter().any(|dir| rel_slash.starts_with(dir.as_str()))
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let len = meta.len();
        if len == 0 || len > MAX_SCANNED_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = project.bytes(rel, MAX_SCANNED_FILE_BYTES) else {
            continue;
        };
        if bytes.iter().take(4096).any(|&b| b == 0) {
            continue;
        }
        if contains_word(&bytes, needle) {
            files_count += 1;
            total_bytes = total_bytes.saturating_add(len);
            if files_count > PUBLIC_SEARCH_FILES || total_bytes >= PUBLIC_SEARCH_BYTES {
                too_many = true;
                break;
            }
        }
    }
    cache.insert(key, too_many);
    Ok(too_many)
}

pub(super) fn unreferenced(
    r: &mut Resolver<'_>,
    id: SymbolId,
    level: Option<u16>,
    project: &Project,
    module_dirs: Option<&[String]>,
    word_expensive: &mut WordCostCache,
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
            project,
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
                    project,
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

/// Mirrors IDEA's `UnusedReturnValueLocalInspection.checkMethod`: returns `true` if
/// `id` is a non-void, non-constructor method with no super method (`!MethodUtils.hasSuper`),
/// at least one resolved project caller (including calls to overriding implementations), and
/// every call site ignores the return value (standalone `expression_statement`).
#[allow(clippy::too_many_arguments)]
pub(super) fn return_value_never_used(
    r: &mut Resolver<'_>,
    id: SymbolId,
    level: Option<u16>,
    project: &Project,
    module_dirs: Option<&[String]>,
    word_expensive: &mut WordCostCache,
    text_cache: &mut HashMap<u32, String>,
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
    // Check in-memory overrides and call sites BEFORE any disk word scan (`word_too_many_occurrences`),
    // because >99% of methods either have a non-void call site or a super method and fail cheaply.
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
        let caller_text = if let Some(cached) = text_cache.get(&site.file) {
            cached.as_str()
        } else {
            let loaded = db.files[site.file as usize].checked_text(project)?;
            text_cache.insert(site.file, loaded);
            text_cache[&site.file].as_str()
        };
        let tree = rivo_syntax::syntax_tree(rivo_syntax::Lang::Java, caller_text, budget)?;
        let span = db.reference(site).at;
        let Some(node) = tree
            .root_node()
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
    let decl_text = if let Some(cached) = text_cache.get(&id.file) {
        cached.as_str()
    } else {
        let loaded = db.files[id.file as usize].checked_text(project)?;
        text_cache.insert(id.file, loaded);
        text_cache[&id.file].as_str()
    };
    if has_javadoc_overload_link(decl_text, s) {
        return Ok(false);
    }
    // Only run the disk `isCheapEnoughToSearch` check for the rare methods whose every
    // resolved call site truly ignored the return value.
    Ok(!((s.has_flag("public") || s.has_flag("protected"))
        && word_too_many_occurrences(project, None, module_dirs, &s.name, word_expensive, budget)?))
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
