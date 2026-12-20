mod generics;
mod inference;
mod inherited;
mod lub;
pub(super) mod qualification;
use super::Resolver;
use crate::SymbolId;
use rivo_java_se::generics::Variance;
use rivo_syntax::Lang;
use std::collections::HashMap;

// Only top-level type references can carry an ambiguity through to
// find_usages and refactoring. Inference treats those as unknown.
type Lookup<T> = Result<T, Vec<SymbolId>>;
pub(super) type Bindings = HashMap<String, Ty>;

// Substituting Pair<T, T> along nested calls can double the size at
// every step even when each type expression in the source is shallow.
const MAX_TYPE_NODES: usize = 1024;
struct Expansion<'a> {
    depth: usize,
    left: &'a mut usize,
}
impl<'a> Expansion<'a> {
    fn new(left: &'a mut usize) -> Self {
        Self { depth: 0, left }
    }
    fn descend(&mut self) -> Expansion<'_> {
        Expansion {
            depth: self.depth + 1,
            left: self.left,
        }
    }
}

/// Signature variables are alpha-renamed by position. A raw substitution
/// inside a type argument is distinct from an explicit Object argument.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Identity {
    #[default]
    Named,
    /// Pin a declaration when a spelling cannot identify it uniquely,
    /// e.g. a local class or a compiled class shadowed in source.
    Declared(SymbolId),
    /// A source variable is identified by its declaring class or method
    /// together with its name. Its upper bound is used for member lookup.
    Variable(SymbolId),
    MethodParameter(u32),
    Raw,
    /// Non-denotable meet of the types in args.
    Intersection,
    /// args[0] is the read bound, args[1] an optional write bound.
    Capture,
}

/// Canonical raw class name with explicit type arguments. The empty type
/// represents missing evidence, never an implicit java.lang.Object.
#[derive(Default, Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Ty {
    pub name: String,
    pub args: Vec<Ty>,
    // A parameterized enclosing instance contributes its own substitutions
    // to a non-static member class (JLS 4.5.2).
    pub enclosing: Option<Box<Ty>>,
    pub dims: usize,
    // Display names do not distinguish sibling block declarations.
    pub identity: Identity,
    pub variance: Variance,
}
impl Ty {
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
    pub fn primitive(&self) -> bool {
        self.dims == 0 && self.primitive_element()
    }
    pub fn primitive_element(&self) -> bool {
        rivo_syntax::java_primitive(&self.name)
    }
    pub fn unknown(&self) -> bool {
        (self.name.is_empty() && self.identity == Identity::Named) || self.name == "var"
    }
    pub fn boxed(&self) -> Self {
        if self.dims > 0 {
            return self.clone();
        }
        let name = match self.name.as_str() {
            "boolean" => "Boolean",
            "byte" => "Byte",
            "short" => "Short",
            "char" => "Character",
            "int" => "Integer",
            "long" => "Long",
            "float" => "Float",
            "double" => "Double",
            _ => return self.clone(),
        };
        Ty::named(name)
    }
    pub fn display(&self) -> String {
        let mut out = if let Some(enclosing) = &self.enclosing {
            format!(
                "{}.{}",
                enclosing.display(),
                self.name.rsplit('.').next().unwrap_or_default()
            )
        } else {
            self.name.clone()
        };
        if self.identity == Identity::Intersection {
            out = self
                .args
                .iter()
                .map(Ty::display)
                .collect::<Vec<_>>()
                .join(" & ");
        } else if self.identity == Identity::Capture {
            out = self.args[0].display();
        } else if !self.args.is_empty() {
            out.push('<');
            out.push_str(
                &self
                    .args
                    .iter()
                    .map(Ty::display)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            out.push('>');
        }
        out.push_str(&"[]".repeat(self.dims));
        match self.variance {
            Variance::Any => "?".into(),
            Variance::Extends => format!("? extends {out}"),
            Variance::Super => format!("? super {out}"),
            Variance::Exact => out,
        }
    }
}

// Names declared inside java.lang are in the same implicit namespace as
// project references without an import. Keep subpackages fully qualified.
pub(super) fn implicit_java_name(name: &str) -> &str {
    name.strip_prefix("java.lang.")
        .filter(|short| !short.contains('.'))
        .unwrap_or(name)
}
fn canonical(name: &str, lang: Lang) -> &str {
    let name = implicit_java_name(name);
    if lang == Lang::Kotlin {
        match name {
            "Int" => "int",
            "Unit" => "void",
            "Any" => "Object",
            "Boolean" => "boolean",
            "Byte" => "byte",
            "Short" => "short",
            "Char" => "char",
            "Long" => "long",
            "Float" => "float",
            "Double" => "double",
            other => other,
        }
    } else {
        name
    }
}

impl Resolver<'_> {
    /// Resolve a source type outside a class (e.g. in module-info.java).
    pub fn file_type(&self, file: u32, text: &str) -> Option<SymbolId> {
        self.class(&self.ty_at(file, None, text, 0))
    }

    pub(super) fn ty(&self, file: u32, owner: Option<u32>, text: &str, bindings: &Bindings) -> Ty {
        let at = owner.map_or(0, |i| self.db.unit(file).symbols[i as usize].at.start);
        self.parse_ty::<false>(
            file,
            owner,
            text,
            bindings,
            at,
            Expansion::new(&mut { MAX_TYPE_NODES }),
        )
        .unwrap_or_default()
    }

    pub(super) fn signature_type(&self, id: SymbolId, text: &str, bindings: &Bindings) -> Ty {
        self.parse_ty::<true>(
            id.file,
            Some(id.local),
            text,
            bindings,
            self.db.symbol(id).at.start,
            Expansion::new(&mut { MAX_TYPE_NODES }),
        )
        .unwrap_or_default()
    }

    pub(super) fn ty_at(&self, file: u32, owner: Option<u32>, text: &str, at: u32) -> Ty {
        self.checked_ty_at(file, owner, text, at)
            .unwrap_or_default()
    }

    pub(super) fn checked_ty_at(
        &self,
        file: u32,
        owner: Option<u32>,
        text: &str,
        at: u32,
    ) -> Lookup<Ty> {
        self.parse_ty::<false>(
            file,
            owner,
            text,
            &Bindings::new(),
            at,
            Expansion::new(&mut { MAX_TYPE_NODES }),
        )
    }

    fn parse_ty<const SIGNATURE: bool>(
        &self,
        file: u32,
        owner: Option<u32>,
        text: &str,
        bindings: &Bindings,
        at: u32,
        mut expansion: Expansion<'_>,
    ) -> Lookup<Ty> {
        if expansion.depth >= 24 || *expansion.left == 0 {
            return Ok(Ty::default());
        }
        *expansion.left -= 1;
        let unit = self.db.unit(file);
        if (SIGNATURE || unit.lang == Lang::Java)
            && let Some(bound) = text.trim().strip_prefix('?')
        {
            let bound = bound.trim();
            let (variance, name) = if let Some(rest) = bound.strip_prefix("super") {
                (Variance::Super, rest)
            } else if let Some(rest) = bound.strip_prefix("extends") {
                (Variance::Extends, rest)
            } else if bound.is_empty() {
                if !SIGNATURE {
                    return Ok(Ty {
                        variance: Variance::Any,
                        ..Ty::default()
                    });
                }
                (Variance::Extends, "Object")
            } else {
                return Ok(Ty::default());
            };
            let mut parameter =
                self.parse_ty::<SIGNATURE>(file, owner, name, bindings, at, expansion.descend())?;
            parameter.variance = variance;
            return Ok(parameter);
        }
        let mut text = text
            .trim()
            .trim_end_matches('?')
            .trim_start_matches("? extends ")
            .trim_start_matches("out ");
        if text.starts_with("? super ") || text == "*" {
            return Ok(Ty::named("Object"));
        }
        // Multi-catch union type (JLS §14.20): compute least upper bound among
        // exception branches so calls like `new RuntimeException(e)` or `e.getCause()`
        // bind cleanly.
        if text.contains('|') {
            let release = self.db.release(file);
            let mut all_exception = true;
            let mut saw_any = false;
            for part in text.split('|').map(str::trim).filter(|s| !s.is_empty()) {
                saw_any = true;
                let branch = self.parse_ty::<SIGNATURE>(
                    file,
                    owner,
                    part,
                    bindings,
                    at,
                    expansion.descend(),
                )?;
                let name = if branch.name.contains('.') {
                    branch.name.clone()
                } else {
                    format!("java.lang.{}", branch.name)
                };
                if rivo_java_se::reference_assignable(&name, "java.lang.Exception", release)
                    != Some(true)
                {
                    all_exception = false;
                }
            }
            if saw_any {
                let lub = if all_exception {
                    "java.lang.Exception"
                } else {
                    "java.lang.Throwable"
                };
                return self.parse_ty::<SIGNATURE>(
                    file,
                    owner,
                    lub,
                    bindings,
                    at,
                    expansion.descend(),
                );
            }
        }
        let mut dims = 0;
        if let Some(t) = text.strip_suffix("...") {
            dims += 1;
            text = t.trim_end();
        }
        while let Some(t) = text.strip_suffix("[]") {
            dims += 1;
            text = t.trim_end();
        }
        // Split only after the last parameterized qualifier. Type arguments
        // in Outer<A>.Inner<B> belong to different declarations.
        let mut enclosing = None;
        let qualified;
        if unit.lang == Lang::Java
            && let Some((outer, suffix)) = member_suffix(text)
        {
            let ty =
                self.parse_ty::<SIGNATURE>(file, owner, outer, bindings, at, expansion.descend())?;
            if ty.unknown() {
                return Ok(Ty::default());
            }
            qualified = format!("{}.{}", ty.name, suffix);
            text = &qualified;
            enclosing = Some(Box::new(ty));
        }
        let (base, raw_args) = if let Some((base, rest)) = text.split_once('<') {
            (base.trim(), rest.strip_suffix('>').unwrap_or(rest))
        } else {
            (text, "")
        };
        if let Some(t) = bindings.get(base) {
            let Some(left) = expansion.left.checked_sub(t.size() - 1) else {
                return Ok(Ty::default());
            };
            *expansion.left = left;
            let mut t = t.clone();
            t.dims += dims;
            return Ok(t);
        }
        let args = split_generics(raw_args)
            .into_iter()
            .map(|s| {
                self.parse_ty::<SIGNATURE>(file, owner, s, bindings, at, expansion.descend())
                    .unwrap_or_default()
            })
            .collect();
        if let Some(local) = unit.local_type_at(base, at) {
            let id = SymbolId { file, local };
            return Ok(Ty {
                name: self.db.fqn(id),
                args,
                dims,
                identity: Identity::Declared(id),
                variance: Variance::Exact,
                enclosing,
            });
        }
        if unit.lang == Lang::Java
            && raw_args.is_empty()
            && !base.contains('.')
            && !rivo_syntax::java_primitive(base)
            && let Some(declaration) = self.variable_owner(file, owner, base)
        {
            return Ok(Ty {
                dims,
                identity: Identity::Variable(declaration),
                ..Ty::named(base)
            });
        }
        let simple = canonical(base, unit.lang);
        let name = if simple.is_empty()
            || simple == "var"
            || simple.chars().next().is_some_and(|ch| ch.is_lowercase())
        {
            simple.to_owned()
        } else {
            self.qualify_in(file, owner, simple, true)?
                .unwrap_or_else(|| simple.to_string())
        };
        let name = if unit.lang == Lang::Java
            && name.contains('.')
            && self.db.types_named(&name).is_empty()
        {
            self.qualified_member(file, owner, &name)?.unwrap_or(name)
        } else {
            name
        };
        let name = if name.starts_with("java.lang.") {
            implicit_java_name(&name).to_owned()
        } else {
            name
        };
        Ok(Ty {
            name,
            args,
            dims,
            enclosing,
            ..Ty::default()
        })
    }

    /// Class denoted by a type reference in the declaration's lexical
    /// context. A type parameter does not denote its first upper bound.
    pub fn referenced_class(
        &self,
        file: u32,
        context: Option<u32>,
        text: &str,
    ) -> Option<SymbolId> {
        self.class(&self.ty(file, context, text, &Bindings::new()))
    }

    /// A navigation snapshot can contain a selected binary in addition
    /// to the Java source defining the same class. Source references use
    /// the source declaration. Two source declarations stay ambiguous.
    fn source_of_pair(&self, a: SymbolId, b: SymbolId) -> Option<SymbolId> {
        let source = match (
            self.db.unit(a.file).binary_version,
            self.db.unit(b.file).binary_version,
        ) {
            (Some(_), None) => b,
            (None, Some(_)) => a,
            _ => return None,
        };
        let unit = self.db.unit(source.file);
        (unit.lang == Lang::Java
            && !unit.is_local_type(source.local)
            && self.db.has_callable_name(source))
        .then_some(source)
    }

    pub(super) fn class(&self, t: &Ty) -> Option<SymbolId> {
        if t.dims > 0 || matches!(t.identity, Identity::Intersection | Identity::Variable(_)) {
            return None;
        }
        if t.identity == Identity::Capture {
            return self.class(&t.args[0]);
        }
        if let Identity::Declared(id) = t.identity {
            return Some(id);
        }
        match self.db.types_named(&t.name) {
            [id] => Some(*id),
            [a, b] => self.source_of_pair(*a, *b),
            [] if !t.name.contains('.') => {
                match self.db.types_named(&format!("java.lang.{}", t.name)) {
                    [id] => Some(*id),
                    _ => None,
                }
            }
            _ => None,
        }
    }
    pub(super) fn immediate_parents(&self, id: SymbolId, ty: &Ty) -> Vec<Ty> {
        self.parents_with::<false>(id, ty)
    }

    pub(super) fn signature_parents(&self, id: SymbolId, ty: &Ty) -> Vec<Ty> {
        self.parents_with::<true>(id, ty)
    }

    fn parents_with<const SIGNATURE: bool>(&self, id: SymbolId, ty: &Ty) -> Vec<Ty> {
        let raw = self.is_raw(id, ty);
        let bindings = if raw {
            Bindings::new()
        } else {
            self.class_params(id, ty)
        };
        let sym = self.db.symbol(id);
        sym.parents
            .iter()
            // A method's start can precede local superclasses declared in the
            // same block. Resolve in the scope of the extending type.
            .map(|p| {
                // A raw class inherits the erased superclass and interfaces
                // even when the declaration uses fixed type arguments.
                let erased;
                let p = if raw {
                    erased = erase_arguments(p);
                    &erased
                } else {
                    p.as_str()
                };
                self.parse_ty::<SIGNATURE>(
                    id.file,
                    sym.owner,
                    p,
                    &bindings,
                    sym.at.start,
                    Expansion::new(&mut { MAX_TYPE_NODES }),
                )
                .unwrap_or_default()
            })
            .collect()
    }
    pub(super) fn lineage(&self, ty: &Ty) -> Vec<(SymbolId, Ty, u32)> {
        self.lineage_with::<false>(ty)
    }

    pub(super) fn signature_lineage(&self, ty: &Ty) -> Vec<(SymbolId, Ty, u32)> {
        self.lineage_with::<true>(ty)
    }

    fn lineage_with<const SIGNATURE: bool>(&self, ty: &Ty) -> Vec<(SymbolId, Ty, u32)> {
        let mut level = Vec::new();
        ty.lineage_roots(&mut level);
        let mut out = vec![];
        while !level.is_empty() && out.len() < 64 {
            let mut next = vec![];
            for (ty, rank) in level {
                let Some(class) = self.class(&ty) else {
                    continue;
                };
                if out.iter().any(|(c, _, _)| *c == class) {
                    continue;
                }
                for parent in self.parents_with::<SIGNATURE>(class, &ty) {
                    next.push((parent, rank + 1));
                }
                out.push((class, ty, rank));
            }
            level = next;
        }
        // Java's hierarchy of method signatures also includes Object for
        // interfaces. Ordinary lookup exposes its public members separately.
        if let Some((first, _, _)) = out.first()
            && (self.db.symbol(*first).kind != rivo_syntax::Kind::Interface
                || SIGNATURE && self.db.unit(first.file).lang == Lang::Java)
            && out.len() < 64
            && let [object] = self.db.types_named("java.lang.Object")
            && !out.iter().any(|(c, _, _)| *c == *object)
        {
            let rank = out.last().map_or(1, |(_, _, r)| r + 1);
            out.push((*object, Ty::named("Object"), rank));
        }
        out
    }
}

fn member_suffix(s: &str) -> Option<(&str, &str)> {
    let start = s.find('<')?;
    let mut level = 0usize;
    let mut split = None;
    for (pos, c) in s.as_bytes().iter().enumerate().skip(start) {
        match c {
            b'<' => level += 1,
            b'>' => {
                level = level.saturating_sub(1);
                if level == 0
                    && let Some(rest) = s[pos + 1..].trim_start().strip_prefix('.')
                {
                    split = Some((&s[..=pos], rest.trim_start()));
                }
            }
            _ => {}
        }
    }
    split
}

/// Erasure removes type arguments from each segment, not the trailing
/// member class or array dimensions.
pub(crate) fn erase_arguments(text: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    let Some(start) = text.find('<') else {
        return Cow::Borrowed(text);
    };
    if text[start..].find('>') == Some(text.len() - start - 1) {
        return Cow::Borrowed(text[..start].trim_end());
    }
    let mut level = 0usize;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => level += 1,
            '>' => level = level.saturating_sub(1),
            _ if level == 0 => out.push(c),
            _ => {}
        }
    }
    Cow::Owned(out)
}

pub(super) fn split_generics(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return vec![];
    }
    let mut level = 0usize;
    let mut parts = vec![];
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '<' => level += 1,
            '>' => level = level.saturating_sub(1),
            ',' if level == 0 => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

impl Resolver<'_> {
    /// Compare overloads after removing generic arguments. A vararg
    /// contributes one array dimension. Nested argument arrays do not.
    pub fn erased_parameters(&self, id: SymbolId) -> Vec<String> {
        let symbol = self.db.symbol(id);
        symbol
            .params
            .iter()
            .map(|param| {
                let ty = self.ty(id.file, Some(id.local), &param.ty, &Bindings::new());
                let base = param
                    .ty
                    .split(['[', '<'])
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches("...")
                    .trim();
                let erased = self.erased_variable(id, base).unwrap_or(ty.name);
                format!("{erased}{}", "[]".repeat(ty.dims))
            })
            .collect()
    }

    pub(super) fn erased_variable(&self, id: SymbolId, base: &str) -> Option<String> {
        let mut name = base;
        let unit = self.db.unit(id.file);
        let mut owner = Some(id.local);
        let mut resolved = None;
        // A method's type parameter may shadow a class parameter. Resolve
        // each successive bound from its own declaration. Cycles are invalid.
        for _ in 0..48 {
            let Some(local) = owner else {
                break;
            };
            let symbol = &unit.symbols[local as usize];
            if !symbol.type_params.iter().any(|t| t == name) {
                owner = symbol.owner;
                continue;
            }
            let Some(bound) = unit.first_bound(symbol, name) else {
                return Some("Object".into());
            };
            let base = bound.split('<').next()?.trim();
            resolved = Some(self.ty(id.file, owner, base, &Bindings::new()).name);
            name = base;
        }
        resolved
    }

    pub fn covariant_return(&self, first: SymbolId, second: SymbolId) -> bool {
        let ret = |id: SymbolId| {
            self.ty(
                id.file,
                Some(id.local),
                &self.db.symbol(id).ty,
                &Bindings::new(),
            )
        };
        let a = ret(first);
        let b = ret(second);
        if a.primitive() || b.primitive() || a.name == "void" || b.name == "void" {
            return a == b;
        }
        self.conversion(&a, &b).is_some()
    }

    /// Present the resolved types used in Java diagnostics, retaining array
    /// dimensions and nested type arguments. Only expand well-known implicit
    /// java.lang names after project definitions and explicit imports win.
    pub fn java_type_text(&self, context: SymbolId, text: &str) -> String {
        fn expand(ty: &mut Ty) {
            if matches!(
                ty.name.as_str(),
                "String"
                    | "Boolean"
                    | "Character"
                    | "Byte"
                    | "Short"
                    | "Integer"
                    | "Long"
                    | "Double"
                    | "Float"
                    | "Void"
                    | "Object"
                    | "Class"
                    | "Number"
                    | "Enum"
                    | "Exception"
                    | "RuntimeException"
                    | "Throwable"
                    | "Error"
                    | "Iterable"
                    | "CharSequence"
                    | "Comparable"
                    | "StringBuilder"
                    | "StringBuffer"
                    | "Runnable"
                    | "Thread"
                    | "AutoCloseable"
                    | "ClassLoader"
            ) {
                ty.name.insert_str(0, "java.lang.");
            }
            for child in &mut ty.args {
                expand(child);
            }
        }
        let mut ty = self.ty(context.file, Some(context.local), text, &Bindings::new());
        if ty.unknown() {
            return text.to_owned();
        }
        expand(&mut ty);
        let resolved = ty.display();
        if text.ends_with("...")
            && let Some(t) = resolved.strip_suffix("[]")
        {
            return format!("{t}...");
        }
        resolved
    }
}

impl Resolver<'_> {
    pub(super) fn platform_return(&self, receiver: &Ty, name: &str, arity: usize) -> Option<Ty> {
        if receiver.dims != 0
            || receiver.primitive()
            || receiver.unknown()
            || self.class(receiver).is_some()
        {
            return None;
        }
        let class = &receiver.name;
        let implicit;
        let key = if class.starts_with("java.") || class.starts_with("javax.") {
            class.as_str()
        } else if !class.contains('.') && class.starts_with(char::is_uppercase) {
            implicit = format!("java.lang.{class}");
            &implicit
        } else {
            return None;
        };
        let ty = rivo_java_se::inferred_return(key, name, arity)?;
        let base = ty.trim_end_matches("[]");
        Some(Ty {
            name: implicit_java_name(base).to_owned(),
            dims: (ty.len() - base.len()) / 2,
            ..Ty::default()
        })
    }
}
