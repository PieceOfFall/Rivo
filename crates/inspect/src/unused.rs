//! Conservative unused-declaration checks. Dynamic framework entry points,
//! possible bindings and unresolved calls are evidence against a warning.
mod entry;
mod spring;
mod usage;
use crate::{Collector, Severity};
use anyhow::Result;
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::{Expr, Kind, Lang, Symbol, Unit, UseKind, is_main};
use std::collections::HashSet;

const REFERENCE_LIMIT: usize = 512;

// Enhanced mode retains its conservative treatment of unresolved annotations.
fn possibly_invoked_by_framework(unit: &Unit, s: &Symbol) -> bool {
    s.annotations
        .iter()
        .any(|a| match rivo_java::annotations::imported(unit, &a.name) {
            "SuppressWarnings" | "java.lang.SuppressWarnings" => false,
            "Deprecated" | "java.lang.Deprecated" => false,
            // An injection constructor alone doesn't make its class reachable.
            "javax.inject.Inject" | "jakarta.inject.Inject" if s.kind == Kind::Constructor => false,
            _ => s.kind != Kind::Method || crate::nullability::declared(unit, a).is_none(),
        })
}

fn candidate(
    r: &Resolver<'_>,
    id: SymbolId,
    role: entry::Role,
    level: Option<u16>,
    has_super: bool,
    enhanced: bool,
) -> bool {
    let s = r.db.symbol(id);
    let unit = r.db.unit(id.file);
    if role.used(s)
        || s.name == "_"
        || s.name.starts_with("ignored")
        || s.has_flag("native")
        || matches!(
            s.name.as_str(),
            "serialVersionUID"
                | "serialPersistentFields"
                | "readObject"
                | "writeObject"
                | "readResolve"
                | "writeReplace"
                | "readObjectNoData"
        )
    {
        return false;
    }
    if s.kind.is_type() {
        let external_spi = s.kind == Kind::Class
            && !s.has_flag("abstract")
            && s.parents.iter().any(|p| {
                let fqn = r.type_name(id, p);
                matches!(
                    fqn.as_str(),
                    "org.springframework.boot.web.servlet.support.SpringBootServletInitializer"
                        | "org.springframework.web.WebApplicationInitializer"
                        | "jakarta.servlet.ServletContainerInitializer"
                        | "javax.servlet.ServletContainerInitializer"
                )
            });
        return !external_spi && !unit.is_local_type(id.local) && !s.is_anonymous();
    }
    let Some(owner) = r.db.owner_type(id) else {
        return false;
    };
    let parent = r.db.symbol(owner);
    // Enhanced mode assumes frameworks may discover the owner's members.
    // This does not turn them into entry points for other inspections.
    if parent.kind == Kind::Annotation || enhanced && possibly_invoked_by_framework(unit, parent) {
        return false;
    }
    match s.kind {
        Kind::Method => !is_main(s, Lang::Java, level) && !has_super,
        Kind::Constructor => {
            if parent.kind != Kind::Class || parent.is_anonymous() {
                return false;
            }
            // Serialization / Throwable public no-arg constructor (IDEA `ImplicitUsageProvider`).
            if s.params.is_empty() && s.has_flag("public") {
                let fqn = r.db.fqn(owner);
                let serializable = r.assignable_types(&fqn).iter().any(|t| {
                    matches!(
                        t.as_str(),
                        "java.io.Serializable"
                            | "java.io.Externalizable"
                            | "java.lang.Throwable"
                            | "java.lang.Exception"
                            | "java.lang.RuntimeException"
                    )
                }) || parent.parents.iter().any(|p| {
                    matches!(
                        p.rsplit('.').next().unwrap_or(p),
                        "Serializable"
                            | "Externalizable"
                            | "Throwable"
                            | "Exception"
                            | "RuntimeException"
                    )
                });
                if serializable {
                    return false;
                }
            }
            true
        }
        Kind::Field | Kind::Constant => !matches!(parent.kind, Kind::Enum | Kind::Record),
        _ => false,
    }
}

fn parameter_candidate(
    r: &Resolver<'_>,
    id: SymbolId,
    level: Option<u16>,
    overrides: bool,
) -> bool {
    let s = r.db.symbol(id);
    if !s.kind.callable()
        || s.params.is_empty()
        || s.has_flag("abstract")
        || s.has_flag("native")
        || matches!(
            s.name.as_str(),
            "readObject" | "writeObject" | "readResolve" | "writeReplace" | "readObjectNoData"
        )
    {
        return false;
    }
    let Some(owner) = r.db.owner_type(id) else {
        return false;
    };
    let parent = r.db.symbol(owner);
    if parent.kind == Kind::Annotation {
        return false;
    }
    if s.kind == Kind::Constructor {
        return parent.kind == Kind::Class && !parent.is_anonymous();
    }
    if is_main(s, Lang::Java, level) {
        return false;
    }
    if s.has_flag("private") || s.has_flag("static") {
        return true;
    }
    if overrides {
        return false;
    }
    let same_name = r.db.named(&s.name);
    same_name.len() <= REFERENCE_LIMIT && !same_name.iter().any(|&other| r.overrides(other, id))
}

fn label(r: &Resolver<'_>, id: SymbolId, s: &Symbol, role: entry::Role) -> String {
    if role.written() && matches!(s.kind, Kind::Field | Kind::Constant) {
        let access = if s.has_flag("private") {
            "Private"
        } else if s.has_flag("public") {
            "Public"
        } else if s.has_flag("protected") {
            "Protected"
        } else {
            "Package-private"
        };
        return format!("{access} field '{}' is assigned but never accessed", s.name);
    }
    let mut category = match s.kind {
        Kind::Method => "Method",
        Kind::Constructor => "Constructor",
        Kind::Field | Kind::Constant => "Field",
        Kind::Interface => "Interface",
        Kind::Enum => "Enum",
        Kind::Record => "Record",
        Kind::Annotation => "Annotation",
        _ => "Class",
    }
    .to_owned();
    if s.has_flag("private") {
        category = if s.kind.is_type() && s.owner.is_some() {
            if matches!(s.kind, Kind::Interface | Kind::Annotation) {
                "Private inner interface".to_owned()
            } else {
                "Private inner class".to_owned()
            }
        } else {
            format!("Private {}", category.to_ascii_lowercase())
        };
    }
    let mut ident = s.name.clone();
    if s.kind.callable() {
        ident.push('(');
        // HighlightMessageUtil uses PsiFormatUtil.formatMethod's default
        // parameter limit and SHOW_TYPE | SHOW_FQ_CLASS_NAMES.
        const MAX_PARAMETERS: usize = 7;
        for (index, parameter) in s.params.iter().take(MAX_PARAMETERS).enumerate() {
            if index != 0 {
                ident.push_str(", ");
            }
            ident.push_str(&r.canonical_type(id, &parameter.ty));
        }
        if s.params.len() > MAX_PARAMETERS {
            ident.push_str(", ...");
        }
        ident.push(')');
    }
    format!("{category} '{ident}' is never used")
}

impl Collector<'_> {
    /// References are sorted by byte offset. Search the actual method body,
    /// including captured reads, rather than other functions with similar names.
    fn unused_type_parameters(
        &mut self,
        r: &Resolver<'_>,
        id: SymbolId,
        s: &Symbol,
        root: tree_sitter::Node<'_>,
        text: &str,
    ) -> Result<()> {
        if !(s.kind.is_type() || matches!(s.kind, Kind::Method | Kind::Constructor)) {
            return Ok(());
        }
        if s.kind == Kind::Method
            && (s.annotated("Override").is_some()
                || s.has_flag("native")
                || r.db
                    .named(&s.name)
                    .iter()
                    .any(|&other| r.overrides(id, other)))
        {
            return Ok(());
        }
        let Some(decl) = root
            .descendant_for_byte_range(s.extent.start as usize, s.extent.end as usize)
            .and_then(|mut n| {
                loop {
                    if matches!(
                        n.kind(),
                        "class_declaration"
                            | "interface_declaration"
                            | "record_declaration"
                            | "method_declaration"
                            | "constructor_declaration"
                    ) {
                        return Some(n);
                    }
                    n = n.parent()?;
                }
            })
        else {
            return Ok(());
        };
        let Some(tp_list) = decl.child_by_field_name("type_parameters") else {
            return Ok(());
        };
        let mut tps = Vec::new();
        let mut cursor = tp_list.walk();
        for ch in tp_list.named_children(&mut cursor) {
            if ch.kind() == "type_parameter"
                && let Some(id_node) = ch
                    .named_children(&mut ch.walk())
                    .find(|n| n.kind() == "type_identifier")
            {
                tps.push((
                    &text[id_node.byte_range()],
                    id_node.start_byte(),
                    id_node.end_byte(),
                ));
            }
        }
        if tps.is_empty() {
            return Ok(());
        }
        let mut used: HashSet<&str> = HashSet::new();
        let mut stack = vec![decl];
        while let Some(node) = stack.pop() {
            let k = node.kind();
            if matches!(k, "line_comment" | "block_comment") {
                continue;
            }
            if k == "type_identifier" {
                let name = &text[node.byte_range()];
                let is_decl_itself = tps.iter().any(|(n, s, e)| {
                    *n == name && node.start_byte() == *s && node.end_byte() == *e
                });
                if !is_decl_itself {
                    used.insert(name);
                }
                continue;
            }
            if k == "method_reference"
                && let Some(first) = node.named_child(0)
                && first.kind() == "identifier"
            {
                used.insert(&text[first.byte_range()]);
            }
            let mut c = node.walk();
            for ch in node.named_children(&mut c) {
                stack.push(ch);
            }
        }
        for (name, start, _) in tps {
            if !used.contains(name) && !self.suppressed(start, "unused") {
                self.add(
                    self.lines.position(start)?,
                    Severity::Warning,
                    Some("unused"),
                    format!("Type parameter '{name}' is never used"),
                );
            }
        }
        Ok(())
    }

    fn unused_parameters(
        &mut self,
        r: &mut Resolver<'_>,
        id: SymbolId,
        root: tree_sitter::Node<'_>,
        entries: &entry::Entries,
    ) -> Result<()> {
        let unit = r.db.unit(id.file);
        let method = r.db.symbol(id);
        if method.params.is_empty() || method.has_flag("abstract") {
            return Ok(());
        }
        let Some(body) = crate::declarations::declaration(root, method)
            .and_then(|d| d.child_by_field_name("body"))
        else {
            return Ok(());
        };
        let first = unit
            .refs
            .partition_point(|r| r.at.start < body.start_byte() as u32);
        let last = unit
            .refs
            .partition_point(|r| r.at.start < body.end_byte() as u32);
        let mut present = HashSet::new();
        for (index, reference) in unit.refs[first..last].iter().enumerate() {
            if index.is_multiple_of(512) {
                self.budget.check()?;
            }
            if reference.kind == UseKind::Value && reference.receiver == Expr::Unqualified {
                if method
                    .params
                    .iter()
                    .any(|p| p.name == reference.name.as_str())
                    && forwards_to_self(r, id, body, reference)
                {
                    continue;
                }
                present.insert(reference.name.as_str());
            }
        }
        for param in &method.params {
            if param.name == "_"
                || param.name.starts_with("ignored")
                || present.contains(param.name.as_str())
                || entries.parameters.contains(&param.at.start)
                || !unit.parameter_annotations(param).is_empty()
                    && self.suppressed(param.at.start as usize, "unused")
            {
                continue;
            }
            self.add(
                self.lines.position(param.at.start as usize)?,
                Severity::Warning,
                Some("unused"),
                format!("Parameter '{}' is never used", param.name),
            );
        }
        Ok(())
    }

    pub(super) fn unused_declarations(
        &mut self,
        r: &mut Resolver<'_>,
        classpath: &rivo_classpath::CheckClasspath,
        file: u32,
        level: Option<u16>,
        root: tree_sitter::Node<'_>,
        text: &str,
    ) -> Result<()> {
        let check_unused = self
            .profile
            .level("unused", Severity::Warning)
            .is_some_and(|s| s >= self.minimum);
        let check_unused_return = self
            .profile
            .level("UnusedReturnValue", Severity::Warning)
            .is_some_and(|s| s >= self.minimum);
        let check_deprecated_used = self
            .profile
            .level("DeprecatedIsStillUsed", Severity::Warning)
            .is_some_and(|s| s >= self.minimum);
        if !check_unused && !check_unused_return && !check_deprecated_used {
            return Ok(());
        }
        let db = r.db;
        let unit = db.unit(file);
        let module_dirs = classpath.module_with_dependents_dirs(db.path(file));
        let entries = entry::Entries::collect(self, r, classpath, file, level)?;
        // A containing type precedes its members in the syntax unit.
        let mut unused_types = HashSet::new();
        let mut property_expensive = usage::WordCostCache::new(self.index);
        let mut contexts = usage::CallContexts::new(self.project, file);
        for (n, s) in unit.symbols.iter().enumerate() {
            if n % 32 == 0 {
                self.budget.check()?;
            }
            let id = SymbolId {
                file,
                local: n as u32,
            };
            let role = entries.roles[n];
            // Both inspections ask SuperMethodsSearch for a non-static
            // signature. Only the method check also considers an interface
            // implemented by a subclass that inherits this implementation.
            let overrides = if (check_unused || check_unused_return)
                && s.kind == Kind::Method
                && !s.has_flag("static")
                && !s.has_flag("private")
                && let Some(owner) = db.owner_type(id)
            {
                match classpath.member_hierarchy(self.project, r, owner, self.budget)? {
                    Some(scope) => scope.has_super_signature(r, id),
                    None => self.enhanced || r.has_super_signature(id, |_| true),
                }
            } else {
                false
            };
            let eligible = candidate(r, id, role, level, overrides, self.enhanced)
                && !(s.kind == Kind::Method && r.has_sibling_super(id, self.budget)?);
            if check_unused && !self.suppressed(s.at.start as usize, "unused") {
                if !role.injected && parameter_candidate(r, id, level, overrides) {
                    self.unused_parameters(r, id, root, &entries)?;
                }
                if !s.type_params.is_empty() {
                    self.unused_type_parameters(r, id, s, root, text)?;
                }
                if eligible
                    && (s.kind != Kind::Constructor
                        || usage::check_constructor(db, id, &unused_types))
                    && usage::unreferenced(
                        r,
                        id,
                        level,
                        module_dirs.as_deref(),
                        &mut property_expensive,
                        self.budget,
                    )?
                {
                    if s.kind.is_type() {
                        unused_types.insert(id.local);
                    }
                    let at = self.lines.position(s.at.start as usize)?;
                    self.add_through(
                        at,
                        rivo_core::Position {
                            line: s.declaration.end_line as usize,
                            column: s.declaration.end_column as usize,
                        },
                        Severity::Warning,
                        Some("unused"),
                        label(r, id, s, role),
                    );
                }
            }
            if check_deprecated_used
                && (s.kind.is_type()
                    || matches!(s.kind, Kind::Method | Kind::Field | Kind::Constant))
                && is_deprecated_symbol(r, id)
                && !self.suppressed(s.at.start as usize, "DeprecatedIsStillUsed")
                && has_non_deprecated_usage(
                    r,
                    id,
                    module_dirs.as_deref(),
                    &mut property_expensive,
                    self.budget,
                )?
            {
                let at = self.lines.position(s.at.start as usize)?;
                self.add(
                    at,
                    Severity::Warning,
                    Some("DeprecatedIsStillUsed"),
                    format!("Deprecated member '{}' is still used", s.name),
                );
            }
            if check_unused_return
                && s.kind == Kind::Method
                && !overrides
                && role.check_return()
                && !self.suppressed(s.at.start as usize, "UnusedReturnValue")
                && usage::return_value_never_used(
                    r,
                    id,
                    level,
                    module_dirs.as_deref(),
                    &mut property_expensive,
                    &mut contexts,
                    self.budget,
                )?
            {
                let at = self.lines.position(s.at.start as usize)?;
                self.add(
                    at,
                    Severity::Warning,
                    Some("UnusedReturnValue"),
                    "Return value of the method is never used".to_owned(),
                );
            }
        }
        Ok(())
    }
}

fn is_deprecated_symbol(r: &Resolver<'_>, id: SymbolId) -> bool {
    let s = r.db.symbol(id);
    s.doc_deprecated
        || s.annotated("Deprecated")
            .is_some_and(|a| crate::annotations::qualified(r, id, a) == "java.lang.Deprecated")
}

/// Mirrors IDEA's `DeprecationInspectionBase.isElementInsideDeprecated`:
/// returns `true` if `site` sits inside any enclosing declaration that is deprecated.
fn is_inside_deprecated(r: &Resolver<'_>, site: rivo_java::RefId) -> bool {
    let db = r.db;
    let unit = db.unit(site.file);
    let mut cur = db.reference(site).owner();
    while let Some(local) = cur {
        let sym = &unit.symbols[local as usize];
        if is_deprecated_symbol(
            r,
            SymbolId {
                file: site.file,
                local,
            },
        ) {
            return true;
        }
        cur = sym.owner;
    }
    false
}

/// Mirrors IDEA's `DeprecatedIsStillUsedInspection.hasUsages`: returns `true` if a
/// deprecated declaration has at least one resolved non-deprecated code reference AND
/// `PsiSearchHelperImpl.isCheapEnoughToSearch(name, useScope, null)` does not return
/// `TOO_MANY_OCCURRENCES` (10 files / 524,288 bytes across project files).
fn has_non_deprecated_usage(
    r: &mut Resolver<'_>,
    id: SymbolId,
    module_dirs: Option<&[String]>,
    word_expensive: &mut usage::WordCostCache<'_>,
    budget: &rivo_core::Budget,
) -> Result<bool> {
    let db = r.db;
    let s = db.symbol(id);
    let refs = db.references_named(&s.name);
    if refs.is_empty() || refs.len() > REFERENCE_LIMIT {
        return Ok(false);
    }
    let mut found_usage = false;
    for (i, &site) in refs.iter().enumerate() {
        if i.is_multiple_of(64) {
            budget.check()?;
        }
        let v = db.reference(site);
        if site.file == id.file && s.extent.contains(&v.at.start) {
            continue;
        }
        if is_inside_deprecated(r, site) {
            continue;
        }
        if let Some(d) = r.definition(site)
            && (d.symbol == id
                || (s.kind.is_type()
                    && db.symbol(d.symbol).kind == Kind::Constructor
                    && db.owner_type(d.symbol) == Some(id)))
        {
            found_usage = true;
            break;
        }
    }
    if !found_usage {
        return Ok(false);
    }
    if s.has_flag("private") {
        return Ok(true);
    }
    let containing_path = db.path(id.file);
    let owner_public = db
        .owner_type(id)
        .map_or(s.has_flag("public"), |o| db.symbol(o).has_flag("public"));
    let package_dirs = if !owner_public && !s.has_flag("protected") {
        containing_path
            .rsplit_once('/')
            .map(|(dir, _)| vec![format!("{dir}/")])
    } else {
        None
    };
    let scope_dirs = package_dirs.as_deref().or(module_dirs);
    Ok(!usage::word_too_many_occurrences(
        None,
        scope_dirs,
        &s.name,
        word_expensive,
        budget,
    )?)
}

/// A direct argument in the same slot of a recursive call is not an
/// independent read. A computation, another slot or an overload is.
fn forwards_to_self(
    r: &mut Resolver<'_>,
    method: SymbolId,
    body: tree_sitter::Node<'_>,
    reference: &rivo_syntax::Reference,
) -> bool {
    let Some(node) = body
        .named_descendant_for_byte_range(reference.at.start as usize, reference.at.end as usize)
    else {
        return false;
    };
    let Some(args) = node.parent().filter(|p| p.kind() == "argument_list") else {
        return false;
    };
    let Some(name) = args
        .parent()
        .filter(|p| p.kind() == "method_invocation")
        .and_then(|inv| inv.child_by_field_name("name"))
    else {
        return false;
    };
    let Some(site) = r.db.reference_at(method.file, name.start_byte() as u32) else {
        return false;
    };
    let symbol = r.db.symbol(method);
    r.db.reference(site).name.as_str() == symbol.name
        && args
            .named_children(&mut args.walk())
            .filter(|arg| !arg.is_extra())
            .position(|arg| arg == node)
            .and_then(|i| symbol.params.get(i))
            .is_some_and(|p| p.name == reference.name.as_str())
        && r.definition(site)
            .is_some_and(|target| target.symbol == method)
}
