//! Resolution is demand-driven within an immutable project snapshot. Unknown
//! receivers and tied overloads remain unresolved rather than becoming name hits.
mod api;
pub use api::ApiMethod;
mod applicability;
mod arity;
mod assignment;
mod call_target;
mod casts;
mod constructors;
mod conversion;
mod diamond;
mod dispatch;
pub use dispatch::CallQualifier;
mod doc_links;
pub(crate) mod doc_parents;
pub(crate) use doc_links::doc_parameter;
mod exceptions;
mod functional;
mod hierarchy;
mod injected;
pub use call_target::{CallQuery, display_call_parameters, display_type as display_call_type};
pub use hierarchy::{CallKey, CallNode, CallOptions, CallProvider, ExternalCall};
pub use injected::{SnippetCaller, SnippetCalls};
mod enclosing;
mod equivalence;
mod lombok;
mod lookup;
mod members;
mod numeric;
mod qualified;
mod recovery;
mod references;
mod reflection;
mod signatures;
mod source_refs;
mod specificity;
mod standalone;
mod super_methods;

mod types;
pub(crate) use types::erase_arguments;
mod usages;
pub use usages::{Direction, Usages};

use crate::{RefId, Snapshot, SymbolId};
use anyhow::{Context, Result, bail, ensure};
use rivo_syntax::{Expr, Kind, Reference, Span, UseKind};
use std::collections::{HashMap, HashSet};
use types::{Bindings, Ty};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct Definition {
    pub symbol: SymbolId,
    pub parameter: Option<u32>,
}
impl From<SymbolId> for Definition {
    fn from(symbol: SymbolId) -> Self {
        Self {
            symbol,
            parameter: None,
        }
    }
}

#[derive(Default, Clone, Debug)]
struct Resolved {
    def: Option<Definition>,
    /// Unique read-only PSI reference after failed applicability, never an edit target.
    recovered: Option<SymbolId>,
    ty: Ty,
    ambiguous: Vec<SymbolId>,
}
impl Resolved {
    fn navigation(&self) -> Option<Definition> {
        self.def.or_else(|| self.recovered.map(Into::into))
    }
    fn bound(id: impl Into<Definition>, ty: Ty) -> Self {
        Self {
            def: Some(id.into()),
            ty,
            ..Self::default()
        }
    }
    fn inferred(ty: Ty) -> Self {
        Self {
            ty,
            ..Self::default()
        }
    }
}

/// A new snapshot invalidates all inter-file facts together, including
/// changes in declarations, parent classes, binary attachments and releases.
#[derive(Default)]
pub(crate) struct ResolutionCache {
    bindings: references::BindingCache,
    injected: injected::InjectedCache,
    exceptions: exceptions::ExceptionCache,
    contracts: arity::ArityCache,
    names: types::qualification::Cache,
    members: members::Cache,
    hex_fields: std::sync::OnceLock<Vec<SymbolId>>,
    packages: std::sync::OnceLock<Vec<u32>>,
}

pub struct Resolver<'a> {
    pub db: &'a Snapshot,
    memo: HashMap<RefId, Resolved>,
    active: HashSet<RefId>,
    operator_depth: u8,
    catalog: Option<&'a (dyn Fn(&str) -> bool + Sync)>,
}
impl<'a> Resolver<'a> {
    pub fn new(db: &'a Snapshot) -> Self {
        Self {
            db,
            memo: HashMap::new(),
            active: HashSet::new(),
            operator_depth: 0,
            catalog: None,
        }
    }
    /// Check signature names and super methods against the archive scope
    /// without loading class bodies or adding items to project lookup.
    pub fn with_type_catalog(mut self, known: &'a (dyn Fn(&str) -> bool + Sync)) -> Self {
        self.catalog = Some(known);
        self
    }

    pub fn at(&mut self, path: &str, line: usize, column: usize) -> Result<Definition> {
        self.at_position(path, line, column, false)
    }

    pub fn navigation_at(&mut self, path: &str, line: usize, column: usize) -> Result<Definition> {
        self.at_position(path, line, column, true)
    }

    fn at_position(
        &mut self,
        path: &str,
        line: usize,
        column: usize,
        navigation: bool,
    ) -> Result<Definition> {
        ensure!(line > 0 && column > 0, "Line and column are 1-based");
        let file = self.db.file(path)?;
        let unit = self.db.unit(file);
        let hit = |span: &Span, name: &str| {
            span.line as usize == line
                && (span.column as usize..span.column as usize + name.encode_utf16().count())
                    .contains(&column)
        };
        for (i, s) in unit.symbols.iter().enumerate() {
            let symbol = SymbolId {
                file,
                local: i as u32,
            };
            if !s.is_anonymous() && hit(&s.at, &s.name) {
                return Ok(symbol.into());
            }
            if let Some(j) = s.params.iter().position(|p| hit(&p.at, &p.name)) {
                return Ok(Definition {
                    symbol,
                    parameter: Some(j as u32),
                });
            }
        }
        if let Some(local) = unit.refs.iter().position(|r| hit(&r.at, &r.name)) {
            let id = RefId {
                file,
                local: local as u32,
            };
            let result = self.resolve(id);
            if navigation && let Some(d) = result.navigation() {
                return Ok(d);
            }
            if !result.ambiguous.is_empty() {
                bail!(
                    "Ambiguous target: {}",
                    result
                        .ambiguous
                        .iter()
                        .map(|id| self.db.signature(*id))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
            return result.def.with_context(|| {
                format!(
                    "No unambiguous source declaration for {}",
                    self.db.reference(id).name
                )
            });
        }
        for import in &unit.imports {
            if hit(&import.at, &import.path) {
                return self.db.lookup(&import.path).map(Into::into);
            }
        }
        bail!("No symbol at {path}:{line}:{column}")
    }

    pub fn definition(&mut self, id: RefId) -> Option<Definition> {
        self.resolve(id).def
    }
    /// Determine the static expression type without looking through an
    /// Object/CharSequence declaration at its current initializer.
    pub fn is_string_expression(&mut self, file: u32, at: u32, value: &Expr) -> bool {
        let ty = self.expr_ty_at(file, None, value, at);
        ty.dims == 0
            && matches!(ty.name.as_str(), "String" | "java.lang.String")
            && self.platform_type(&ty)
    }

    pub fn expr_type_name(&mut self, file: u32, at: u32, value: &Expr) -> Option<String> {
        let ty = self.expr_ty_at(file, None, value, at);
        (!ty.unknown()).then(|| ty.display())
    }

    pub fn inferred_type(&mut self, id: RefId) -> Option<String> {
        let ty = self.resolve(id).ty;
        (!ty.unknown()).then(|| ty.display())
    }

    /// Resolve just the receiver, without resolving a library method's arguments.
    pub fn receiver_type(&mut self, id: RefId) -> Option<String> {
        let r = self.db.reference(id);
        let ty = self.receiver(id.file, r);
        (!ty.unknown()).then(|| ty.display())
    }

    /// Receiver and argument types independent of whether the target library
    /// member itself has a declaration in the project snapshot.
    pub fn call_types(&mut self, id: RefId) -> (Option<String>, Vec<Option<String>>) {
        let r = self.db.reference(id);
        let ty = self.receiver(id.file, r);
        let args = self
            .arguments(id.file, r)
            .into_iter()
            .map(|t| (!t.unknown()).then(|| t.display()))
            .collect();
        ((!ty.unknown()).then(|| ty.display()), args)
    }

    fn resolve(&mut self, id: RefId) -> Resolved {
        if let Some(existing) = self.memo.get(&id) {
            return existing.clone();
        }
        if self.active.len() >= 32 || !self.active.insert(id) {
            return Resolved::default();
        }
        let result = self.resolve_inner(id);
        self.active.remove(&id);
        if self.memo.len() < 65_536 {
            self.memo.insert(id, result.clone());
        }
        result
    }

    fn receiver(&mut self, file: u32, r: &Reference) -> Ty {
        let receiver = self.expr_ty_at(file, r.owner(), &r.receiver, r.at.start);
        self.read_receiver(receiver)
    }

    fn expr_ty(&mut self, file: u32, owner: Option<u32>, expr: &Expr) -> Ty {
        let at = owner.map_or(0, |i| self.db.unit(file).symbols[i as usize].at.start);
        self.expr_ty_at(file, owner, expr, at)
    }

    fn expr_ty_at(&mut self, file: u32, owner: Option<u32>, expr: &Expr, at: u32) -> Ty {
        match expr {
            Expr::Operation(op) => {
                // Also bound recursion across separately stored local initializers.
                if self.operator_depth >= 24 {
                    return Ty::default();
                }
                self.operator_depth += 1;
                let lhs = self.expr_ty_at(file, owner, &op.left, at);
                let rhs = self.expr_ty_at(file, owner, &op.right, at);
                self.operator_depth -= 1;
                standalone::result_type(op.operator.promotion(), lhs, rhs).unwrap_or_default()
            }
            Expr::Integral(n) => Ty::named(n.name()),
            Expr::Typed(text) => self.ty_at(file, owner, text, at),
            Expr::Unknown | Expr::Unqualified => Ty::default(),
            Expr::ArrayItem(start, levels) => {
                let mut result = self.expr_ty(file, owner, &Expr::Ref(*start));
                if result.dims < *levels as usize {
                    return Ty::default();
                }
                result.dims -= *levels as usize;
                result
            }
            Expr::Null => Ty::named("<null>"),
            Expr::Functional(_) => Ty::named("<lambda>"),
            Expr::LambdaInput(start, index) => self
                .lambda_input(file, owner, *start, *index)
                .unwrap_or_default(),
            Expr::Ref(start) => {
                // The new expression has the anonymous implementation's
                // type. Its type token still names the supertype for edits.
                if let Some(local) = self.db.unit(file).anonymous_at(*start) {
                    let id = SymbolId { file, local };
                    let mut ty = Ty::named(self.db.fqn(id));
                    ty.identity = types::Identity::Declared(id);
                    ty
                } else if let Some(id) = self.db.reference_at(file, *start) {
                    self.resolve(id).ty
                } else {
                    Ty::default()
                }
            }
            Expr::EnclosingThis(name) => self.enclosing_this(file, owner, name),
            Expr::QualifiedSuper(name) => self.super_expression_type(file, owner, Some(name)),
            Expr::Super => self.super_expression_type(file, owner, None),
            Expr::This => {
                let Some(local) = self.db.unit(file).enclosing_type(owner) else {
                    return Ty::default();
                };
                let id = SymbolId {
                    file,
                    local: local as u32,
                };
                self.declaration_type(id)
            }
        }
    }

    fn resolve_inner(&mut self, id: RefId) -> Resolved {
        let db = self.db;
        let file = id.file;
        let unit = db.unit(file);
        let reference = db.reference(id);
        let owner = reference.owner();
        let bare = reference.receiver == Expr::Unqualified;
        let name = &reference.name;
        if reference.kind == UseKind::ClassLookup {
            return self.lookup_class(id).unwrap_or_default();
        }
        if reference.kind == UseKind::MethodLookup {
            return self.lookup_method(id, false);
        }
        if matches!(reference.kind, UseKind::Type | UseKind::New) {
            let qualified = if let Expr::Typed(fqn) = &reference.receiver {
                fqn
            } else {
                name
            };
            let ty = match self.checked_ty_at(file, owner, qualified, reference.at.start) {
                Ok(ty) => ty,
                Err(ambiguous) => {
                    return Resolved {
                        ambiguous,
                        ..Resolved::default()
                    };
                }
            };
            if let Some(class) = self.class(&ty) {
                if reference.kind == UseKind::New {
                    let args = self.arguments(file, reference);
                    let mut ctor = self.member(file, &ty, reference, &args);
                    if ctor.def.is_some() || !ctor.ambiguous.is_empty() {
                        ctor.ty = ty;
                        return ctor;
                    }
                }
                return Resolved::bound(class, ty);
            }
            return Resolved::inferred(ty);
        }
        if bare
            && reference.kind == UseKind::Value
            && let Some(local) = owner.and_then(|owner| self.local(file, owner, reference))
        {
            return local;
        }
        let receiver = if bare {
            self.expr_ty(file, owner, &Expr::This)
        } else {
            self.receiver(file, reference)
        };
        if reference.kind == UseKind::Value
            && receiver.dims > 0
            && name == "length"
            && unit.lang == rivo_syntax::Lang::Java
        {
            return Resolved::inferred(Ty::named("int"));
        }
        if reference.kind == UseKind::MethodRef
            && unit.lang == rivo_syntax::Lang::Java
            && let Some(selected) = self.method_reference(id, &receiver)
        {
            return selected;
        }
        let args = self.arguments(file, reference);
        if !bare
            && receiver.unknown()
            && reference.kind == UseKind::Value
            && let Some(qualified) = self.qualified_type(id)
        {
            return qualified;
        }
        if reference.kind == UseKind::Call
            && unit.lang == rivo_syntax::Lang::Java
            && let Some(projected) = self.project_call(file, reference, &receiver, &args)
        {
            if self.class(&receiver).is_some() {
                let mut member = self.member(file, &receiver, reference, &args);
                member.ty = projected;
                return member;
            }
            return Resolved::inferred(projected);
        }
        let member = self.member(file, &receiver, reference, &args);
        if reference.kind == UseKind::Value
            && unit.lang == rivo_syntax::Lang::Java
            && member.def.is_none()
            && member.ambiguous.is_empty()
            && member.ty.unknown()
            && !bare
            && let Some(ty) = self.field_result(&receiver, name, db.release(file))
        {
            return Resolved::inferred(ty);
        }
        if !bare || member.def.is_some() || !member.ambiguous.is_empty() || !member.ty.unknown() {
            return member;
        }
        if let Some(captured) = self.captured(file, reference, &args) {
            return captured;
        }
        if reference.kind == UseKind::Value && unit.lang == rivo_syntax::Lang::Java {
            if let Some(field) = self.imported_field(file, reference) {
                return field;
            }
        } else {
            for import in &unit.imports {
                if !import.is_static {
                    continue;
                }
                let Some((class, item)) = import.path.rsplit_once('.') else {
                    continue;
                };
                if item != "*" && item != name {
                    continue;
                }
                let member = self.member(file, &Ty::named(class), reference, &args);
                if member.def.is_some() {
                    return member;
                }
            }
        }
        if reference.kind == UseKind::Value || unit.lang == rivo_syntax::Lang::Kotlin {
            let ty = if bare {
                self.ty_at(file, owner, name, reference.at.start)
            } else {
                self.ty(file, owner, name, &Bindings::new())
            };
            if let Some(class) = self.class(&ty) {
                return Resolved::bound(class, ty);
            }
            if name.starts_with(char::is_uppercase) {
                return Resolved::inferred(ty);
            }
        }
        Resolved::default()
    }

    fn arguments(&mut self, file: u32, reference: &Reference) -> Vec<Ty> {
        reference
            .args
            .iter()
            .map(|expr| self.expr_ty_at(file, reference.owner(), expr, reference.at.start))
            .collect()
    }

    fn local(&mut self, file: u32, owner: u32, r: &Reference) -> Option<Resolved> {
        let d = self
            .db
            .local_definition(SymbolId { file, local: owner }, r.at.start, &r.name)?;
        let s = self.db.symbol(d.symbol);
        let ty = if let Some(i) = d.parameter {
            self.ty(
                file,
                Some(owner),
                &s.params[i as usize].ty,
                &Bindings::new(),
            )
        } else if s.ty == "var" || s.ty.is_empty() {
            self.expr_ty_at(file, s.owner, &s.value, s.at.start)
        } else {
            self.ty_at(file, s.owner, &s.ty, s.at.start)
        };
        Some(Resolved::bound(d, ty))
    }
}

impl Resolver<'_> {
    /// Class of a typed local, member or return value in declaration context.
    /// Resolve a source type in the same scope as a declaration. Missing or
    /// external classes retain their best qualified names without loading jars.
    pub fn type_name(&self, context: SymbolId, text: &str) -> String {
        self.ty(context.file, Some(context.local), text, &Bindings::new())
            .name
    }
    /// Superclasses and interfaces known in this source snapshot, including
    /// direct external parents with no bundled source declaration.
    pub fn assignable_types(&self, qualified: &str) -> Vec<String> {
        let mut names = std::collections::BTreeSet::from([qualified.to_owned()]);
        for (id, ty, _) in self.lineage(&Ty::named(qualified)) {
            for parent in self.immediate_parents(id, &ty) {
                if !parent.name.is_empty() {
                    names.insert(parent.name);
                }
            }
        }
        names.into_iter().collect()
    }
    /// Reachable superclass/interface names and actual type arguments after
    /// substituting generic parameters along the source inheritance chain.
    pub fn generic_supertypes(&self, id: SymbolId) -> Vec<(String, Vec<String>)> {
        self.lineage(&self.declaration_type(id))
            .into_iter()
            .flat_map(|(parent, bound, _)| self.immediate_parents(parent, &bound))
            .filter(|ty| !ty.args.is_empty())
            .map(|ty| (ty.name, ty.args.into_iter().map(|t| t.name).collect()))
            .collect()
    }

    pub fn declared_type(&self, id: SymbolId) -> Option<SymbolId> {
        let s = self.db.symbol(id);
        self.class(&self.ty(id.file, s.owner, &s.ty, &Bindings::new()))
    }
}
