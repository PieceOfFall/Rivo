//! Java doc references are polyvariant. Usage search examines all matches,
//! while the documentation provider displays a single navigation target.
use super::{Bindings, Resolver, Ty, doc_parents::Declaration, types::split_generics};
use crate::SymbolId;
use anyhow::Result;
use rivo_core::Budget;
use rivo_syntax::{
    Kind,
    javadoc::{DocReference, Link},
};
use std::collections::HashSet;

/// Drop a parameter's optional name without splitting inside a generic type.
pub(crate) fn doc_parameter(raw: &str) -> (&str, &str) {
    let raw = raw.trim();
    if let Some((ty, name)) = raw.rsplit_once(char::is_whitespace)
        && !ty.trim_end().ends_with(['<', ','])
        && !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '$')
    {
        (ty.trim_end(), name)
    } else {
        (raw, "")
    }
}

impl Resolver<'_> {
    /// Like the project package index, include parent packages across
    /// source sets. Only store one file id per distinct package, in name
    /// order, and invalidate it with the snapshot's other resolution data.
    pub fn has_source_package(&self, name: &str, budget: &Budget) -> Result<bool> {
        budget.check()?;
        if name.is_empty() || name.ends_with('.') {
            return Ok(false);
        }
        let packages = &self.db.resolution.packages;
        if packages.get().is_none() {
            let mut files = std::collections::BTreeMap::new();
            for (i, source) in self.db.files.iter().enumerate() {
                if i % 256 == 0 {
                    budget.check()?;
                }
                let package = source.unit.package.as_str();
                if !package.is_empty() {
                    files.entry(package).or_insert(u32::try_from(i)?);
                }
            }
            budget.check()?;
            let _ = packages.set(files.into_values().collect());
        }
        let ids = packages.get().expect("package index initialized");
        let package = |file: &u32| self.db.unit(*file).package.as_str();
        if ids.binary_search_by(|file| package(file).cmp(name)).is_ok() {
            return Ok(true);
        }
        let prefix = format!("{name}.");
        let next = ids.partition_point(|file| package(file) < prefix.as_str());
        Ok(ids
            .get(next)
            .is_some_and(|file| package(file).starts_with(&prefix)))
    }

    pub fn doc_class(&self, file: u32, context: Option<u32>, qualifier: &str) -> Option<SymbolId> {
        match qualifier {
            "" | "this" | "super" => {
                let class = SymbolId {
                    file,
                    local: self.db.unit(file).enclosing_type(context)? as u32,
                };
                if qualifier == "super" {
                    self.direct_super_types(class)
                        .into_iter()
                        .filter_map(|(_, id)| id)
                        .find(|&id| self.db.symbol(id).kind == Kind::Class)
                        .or_else(|| {
                            let [parent] = self.db.types_named(self.doc_implicit_super(class))
                            else {
                                return None;
                            };
                            (*parent != class).then_some(*parent)
                        })
                } else {
                    Some(class)
                }
            }
            _ => self.referenced_class(file, context, qualifier),
        }
    }

    pub fn doc_implicit_super(&self, class: SymbolId) -> &'static str {
        match self.db.symbol(class).kind {
            Kind::Enum => "java.lang.Enum",
            Kind::Record => "java.lang.Record",
            _ => "java.lang.Object",
        }
    }

    /// A documentation reference resolves even when its target is private.
    /// JavaDocReferenceInspection checks modifiers afterwards, at the owner
    /// of the comment and with a null access object. The caller separately
    /// checks membership in the owner's resolve scope.
    pub fn doc_accessible(&self, file: u32, context: Option<u32>, id: SymbolId) -> bool {
        let db = self.db;
        let target = db.symbol(id);
        if target.has_flag("public") {
            return true;
        }
        let enclosing = |class| db.owner_type(class);
        // The binary index flattens member classes as p.Outer.Inner. Use
        // the class file's package for package-private access.
        let origin = db.unit(id.file);
        let package = origin
            .binary_source
            .as_deref()
            .map_or(origin.package.as_str(), |name| {
                name.rsplit_once('.').map_or("", |(package, _)| package)
            });
        let owner = enclosing(id).or_else(|| {
            if origin.binary_version.is_some()
                && package != origin.package
                && let [parent] = db.types_named(&origin.package)
            {
                return Some(*parent);
            }
            None
        });
        if target.has_flag("private") {
            return db.in_private_scope(file, context, id);
        }
        let place = self.doc_class(file, context, "");
        if db.unit(file).package == package
            || owner.is_some_and(|class| {
                matches!(db.symbol(class).kind, Kind::Interface | Kind::Annotation)
                    || (db.symbol(class).kind == Kind::Enum && target.kind == Kind::Constant)
            })
        {
            return true;
        }
        target.has_flag("protected")
            && owner.is_some_and(|declaring| {
                std::iter::successors(place, |&current| enclosing(current)).any(|class| {
                    // JavaClassSupersImpl accepts Object as an ancestor
                    // even for interfaces. Candidate collection is stricter.
                    db.types_named("java.lang.Object") == [declaring]
                        || self
                            .doc_lineage(class)
                            .iter()
                            .any(|(parent, _, _)| *parent == declaring)
                })
            })
    }

    pub fn doc_type_parameter(&self, file: u32, context: Option<u32>, name: &str) -> bool {
        let unit = self.db.unit(file);
        std::iter::successors(context, |&local| unit.symbols[local as usize].owner).any(|local| {
            unit.symbols[local as usize]
                .type_params
                .iter()
                .any(|n| n == name)
        })
    }

    /// All candidates checked by the documentation inspection, including
    /// overloads when the parameter list was omitted.
    pub fn doc_candidates(
        &self,
        file: u32,
        context: Option<u32>,
        class: SymbolId,
        link: Link<'_>,
        budget: &Budget,
    ) -> Result<Vec<SymbolId>> {
        self.doc_members(file, context, class, link, false, budget)
    }

    /// The implicit enum methods and record accessors have no separate
    /// source declaration. Keep them out of usages and navigation targets.
    pub fn implicit_doc_member(
        &self,
        file: u32,
        context: Option<u32>,
        class: SymbolId,
        link: Link<'_>,
    ) -> bool {
        let Some(name) = link.member else {
            return false;
        };
        let symbol = self.db.symbol(class);
        let empty = link.signature().is_none_or(str::is_empty);
        match symbol.kind {
            Kind::Enum if !symbol.is_anonymous() => match name {
                "values" => empty,
                "valueOf" => link.signature().is_none_or(|params| {
                    matches!(self.doc_signature(file, context, params).as_slice(), [p] if p.name=="String" && p.dims==0)
                }),
                _ => false
            },
            Kind::Record if name == symbol.name => link.signature().is_none_or(|params| {
                let args = self.doc_signature(file, context, params);
                self.doc_signature_matches(class, &args, &Bindings::new())
            }),
            Kind::Record if empty => symbol.params.iter().any(|p| p.name == name),
            _ => false,
        }
    }

    fn doc_lineage(&self, class: SymbolId) -> Vec<(SymbolId, Ty, u32)> {
        let declared = self.declaration_type(class);
        let mut lineage = self.lineage(&declared);
        let parent = match self.db.symbol(class).kind {
            Kind::Enum => Ty {
                args: vec![declared],
                ..Ty::named("Enum")
            },
            Kind::Record => Ty::named("Record"),
            _ => return lineage,
        };
        // A source enum or record has an implicit parent before Object.
        // Prefer Object's rank from that parent over the implicit fallback
        // appended to the ordinary source lineage.
        let supers = self.lineage(&parent);
        if !supers.is_empty()
            && let [object] = self.db.types_named("java.lang.Object")
        {
            lineage.retain(|(owner, _, _)| owner != object);
        }
        for (id, ty, depth) in supers {
            if !lineage.iter().any(|(owner, _, _)| *owner == id) {
                lineage.push((id, ty, depth + 1));
            }
        }
        lineage.sort_by_key(|(_, _, depth)| *depth);
        lineage
    }

    fn doc_signature(&self, file: u32, context: Option<u32>, parameters: &str) -> Vec<Ty> {
        self.parameter_types(file, context, split_generics(parameters).into_iter())
    }

    fn parameter_types<'a>(
        &self,
        file: u32,
        context: Option<u32>,
        parts: impl Iterator<Item = &'a str>,
    ) -> Vec<Ty> {
        let mut types: Vec<_> = parts
            .map(|p| self.ty(file, context, doc_parameter(p).0, &Bindings::new()))
            .collect();
        if let Some(local) = context
            && !types.iter().any(|t| t.dims == 0 && !t.args.is_empty())
        {
            for ty in &mut types {
                if let Some(erased) = self.erased_variable(SymbolId { file, local }, &ty.name) {
                    ty.name = erased;
                }
            }
        }
        types
    }

    fn doc_signature_matches(&self, id: SymbolId, args: &[Ty], bindings: &Bindings) -> bool {
        let method = self.db.symbol(id);
        if method.params.len() != args.len() {
            return false;
        }
        let strict = args.iter().any(|ty| ty.dims == 0 && !ty.args.is_empty());
        method.params.iter().zip(args).all(|(p, expected)| {
            let actual = self.ty(id.file, Some(id.local), &p.ty, bindings);
            if actual.unknown() || expected.unknown() {
                return false;
            }
            if strict {
                return actual == *expected;
            }
            let name = self
                .erased_variable(id, &actual.name)
                .unwrap_or(actual.name);
            name == expected.name && actual.dims == expected.dims
        })
    }

    /// Search the referring class, its inherited declarations and finally
    /// enclosing classes. PSI resolves #field before looking for a method.
    /// The provider also checks nested classes when producing a hyperlink.
    pub(crate) fn doc_members(
        &self,
        file: u32,
        context: Option<u32>,
        scope: SymbolId,
        link: Link<'_>,
        for_display: bool,
        budget: &Budget,
    ) -> Result<Vec<SymbolId>> {
        let Some(name) = link.member else {
            return Ok(Vec::new());
        };
        let signature = link.signature().map(|params| {
            if for_display {
                // JavaDocUtil tokenizes on commas before creating each
                // type independently. PSI inspection uses whole holders.
                self.parameter_types(
                    file,
                    context,
                    params.split(',').filter(|s| !s.trim().is_empty()),
                )
            } else {
                self.doc_signature(file, context, params)
            }
        });
        let db = self.db;
        let named = db.named(name);
        let mut current = Some(scope);
        while let Some(class) = current {
            budget.check()?;
            let mut methods = Vec::new();
            let mut inner = None;
            let mut hidden = HashSet::new();
            for (owner, ty, depth) in self.doc_lineage(class) {
                let first = named.partition_point(|id| id.file < owner.file);
                let candidates = named[first..].iter().take_while(|id| id.file == owner.file);
                let bindings = std::cell::OnceCell::new();
                for (i, &id) in candidates.enumerate() {
                    if i.is_multiple_of(128) {
                        budget.check()?;
                    }
                    let s = db.symbol(id);
                    if s.owner != Some(owner.local) {
                        continue;
                    }
                    if signature.is_none() && matches!(s.kind, Kind::Field | Kind::Constant) {
                        return Ok(vec![id]);
                    }
                    if for_display && signature.is_none() && s.kind.is_type() && inner.is_none() {
                        inner = Some(id);
                    }
                    if !s.kind.callable() || (s.kind == Kind::Constructor && owner != class) {
                        continue;
                    }
                    // PsiDocMethodOrFieldRef.findMethods hides an overridden
                    // declaration even when the override fails the signature
                    // test. The substitutor is for scope.getSuperClass()
                    // only, not every ancestor in the transitive hierarchy.
                    if hidden.contains(&id) {
                        continue;
                    }
                    // Only direct super signatures of an unfiltered method
                    // are added. A filtered parent does not hide its own
                    // parents, which may still match by erased signature.
                    if s.kind == Kind::Method
                        && !s.has_flag("private")
                        && !s.has_flag("static")
                        && named.len() > 1
                    {
                        let graph = self.documentation_hierarchy(id, owner, None, budget)?;
                        for i in graph.displayed(self, db.release(id.file)) {
                            if let Some(method) = &graph.owners[i].method
                                && let Declaration::Source(parent) = method.declaration
                            {
                                hidden.insert(parent);
                            }
                        }
                    }
                    if let Some(args) = &signature {
                        let actual = bindings.get_or_init(|| {
                            if depth == 1 && db.symbol(owner).kind == Kind::Class {
                                self.class_params(owner, &ty)
                            } else {
                                Bindings::new()
                            }
                        });
                        if !self.doc_signature_matches(id, args, actual) {
                            continue;
                        }
                    }
                    methods.push(id);
                }
            }
            if let Some(inner) = inner {
                return Ok(vec![inner]);
            }
            if !methods.is_empty() {
                return Ok(methods);
            }
            if name == db.symbol(class).name && signature.as_ref().is_none_or(Vec::is_empty) {
                return Ok(vec![class]);
            }
            current = db.owner_type(class);
        }
        Ok(Vec::new())
    }

    pub fn doc_references(
        &self,
        file: u32,
        site: &DocReference,
        target: SymbolId,
        budget: &Budget,
    ) -> Result<bool> {
        let db = self.db;
        let symbol = db.symbol(target);
        let Some(mut link) = Link::parse(&site.text) else {
            return Ok(false);
        };
        if link.qualifier.contains('<') {
            // The closing angle returns the lexer to comment text.
            // A following '#...' is a label, not another usage.
            link.qualifier = link.class_holder();
            link.member = None;
            link.parameters = None;
        }
        if symbol.kind.is_type() {
            // LocalRefUseInfo.Builder.registerLocalRef ignores self-references.
            if target.file == file
                && (site.context == Some(target.local) || symbol.extent.contains(&site.start))
            {
                return Ok(false);
            }
            if !matches!(link.qualifier, "" | "this" | "super")
                && let Some(class) = self.doc_class(file, site.context, link.qualifier)
            {
                if target == class {
                    return Ok(true);
                }
                // A qualified nested name references its explicitly written
                // outer types. A simple imported name does not.
                let mut rest = link.qualifier;
                let mut current = class;
                while let Some((prefix, _)) = rest.rsplit_once('.')
                    && let Some(outer) = db.owner_type(current)
                {
                    if outer == target && prefix.rsplit('.').next() == Some(symbol.name.as_str()) {
                        return Ok(true);
                    }
                    current = outer;
                    rest = prefix;
                }
            }
            let mut types = if link.qualifier.contains('<') {
                self.ty(file, site.context, link.qualifier, &Bindings::new())
                    .args
            } else if let Some(params) = link.signature() {
                self.doc_signature(file, site.context, params)
            } else {
                return Ok(false);
            };
            while let Some(mut ty) = types.pop() {
                ty.dims = 0;
                if self.class(&ty) == Some(target) {
                    return Ok(true);
                }
                types.extend(ty.args);
            }
            return Ok(false);
        }
        if link.member != Some(symbol.name.as_str()) {
            return Ok(false);
        }
        let Some(scope) = self.doc_class(file, site.context, link.qualifier) else {
            return Ok(false);
        };
        let matches = self.doc_members(file, site.context, scope, link, false, budget)?;
        // The Java searcher can also follow an unambiguous virtual
        // reference back to the signature it implements.
        Ok(matches.contains(&target) || matches.len() == 1 && self.overrides(matches[0], target))
    }
}
