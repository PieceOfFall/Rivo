mod inherited;
use super::Resolver;
use crate::SymbolId;
use rivo_syntax::Lang;
use std::collections::HashMap;

// Only top-level type references can carry an ambiguity through to
// find_usages and refactoring. Inference treats those as unknown.
type Lookup<T> = Result<T, Vec<SymbolId>>;
pub(super) type Bindings = HashMap<String, Ty>;

/// Canonical raw class name with explicit type arguments. The empty type
/// represents missing evidence, never an implicit java.lang.Object.
#[derive(Default, Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Ty {
    pub name: String,
    pub args: Vec<Ty>,
    pub dims: usize,
    // Display names do not distinguish sibling block declarations.
    pub local: Option<SymbolId>,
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
        matches!(
            self.name.as_str(),
            "boolean" | "byte" | "short" | "char" | "int" | "long" | "float" | "double"
        )
    }
    pub fn unknown(&self) -> bool {
        self.name.is_empty() || self.name == "var"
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
        let mut out = self.name.clone();
        if !self.args.is_empty() {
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
        out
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
    pub(super) fn ty(&self, file: u32, owner: Option<u32>, text: &str, bindings: &Bindings) -> Ty {
        let at = owner.map_or(0, |i| self.db.unit(file).symbols[i as usize].at.start);
        self.parse_ty(file, owner, text, bindings, at, 0)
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
        self.parse_ty(file, owner, text, &Bindings::new(), at, 0)
    }

    fn parse_ty(
        &self,
        file: u32,
        owner: Option<u32>,
        text: &str,
        bindings: &Bindings,
        at: u32,
        depth: usize,
    ) -> Lookup<Ty> {
        if depth >= 24 {
            return Ok(Ty::default());
        }
        let unit = self.db.unit(file);
        let mut text = text
            .trim()
            .trim_end_matches('?')
            .trim_start_matches("? extends ")
            .trim_start_matches("out ");
        if text.starts_with("? super ") || text == "*" {
            return Ok(Ty::named("Object"));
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
        let (base, raw_args) = if let Some((base, rest)) = text.split_once('<') {
            (base.trim(), rest.strip_suffix('>').unwrap_or(rest))
        } else {
            (text, "")
        };
        if let Some(t) = bindings.get(base) {
            let mut t = t.clone();
            t.dims += dims;
            return Ok(t);
        }
        let args = split_generics(raw_args)
            .into_iter()
            .map(|s| {
                self.parse_ty(file, owner, s, bindings, at, depth + 1)
                    .unwrap_or_default()
            })
            .collect();
        if let Some(local) = unit.local_type_at(base, at) {
            let id = SymbolId { file, local };
            return Ok(Ty {
                name: self.db.fqn(id),
                args,
                dims,
                local: Some(id),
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
            local: None,
        })
    }

    fn qualify_in(
        &self,
        file: u32,
        owner: Option<u32>,
        short: &str,
        inherit: bool,
    ) -> Lookup<Option<String>> {
        let unit = self.db.unit(file);
        let prefix = short.split('.').next().unwrap_or(short);
        let rest = &short[prefix.len()..];
        let mut current = unit.enclosing_type(owner);
        while let Some(class) = current {
            let id = SymbolId {
                file,
                local: class as u32,
            };
            let sym = self.db.symbol(id);
            if sym.name == short {
                return Ok(Some(self.db.fqn(id)));
            }
            let key = format!("{}.{short}", self.db.fqn(id));
            if self
                .db
                .types_named(&key)
                .iter()
                .any(|id| !self.db.unit(id.file).is_local_type(id.local))
            {
                return Ok(Some(key));
            }
            if inherit
                && unit.lang == Lang::Java
                && !sym.parents.is_empty()
                && !sym.type_params.iter().any(|p| p == prefix)
                && let Some(inherited) = self.inherited_type(id, prefix)?
            {
                return Ok(Some(format!("{}{rest}", self.db.fqn(inherited))));
            }
            current = sym
                .owner
                .filter(|i| *i < id.local)
                .and_then(|o| unit.enclosing_type(Some(o)));
        }
        if let Some(import) = unit
            .imports
            .iter()
            .find(|i| i.alias.as_deref().or_else(|| i.path.rsplit('.').next()) == Some(prefix))
        {
            return Ok(Some(format!(
                "{}{}",
                implicit_java_name(&import.path),
                rest
            )));
        }
        if !unit.package.is_empty() {
            let local = format!("{}.{short}", unit.package);
            if !self.db.types_named(&local).is_empty()
                || self.catalog.is_some_and(|known| known(&local))
                || ((local.starts_with("java.") || local.starts_with("javax."))
                    && rivo_java_se::is_platform_type(&local))
            {
                return Ok(Some(local));
            }
        }
        if !self.db.types_named(short).is_empty() {
            return Ok(Some(short.into()));
        }
        if let Some(class) = unit.enclosing_type(owner) {
            let parents = &unit.symbols[class].parents;
            if !parents.is_empty()
                && let Some(name) = self.inherited_platform_type(file, parents, short)
            {
                return Ok(Some(name));
            }
        }
        let mut stars = unit
            .imports
            .iter()
            .filter_map(|i| i.path.strip_suffix(".*"))
            .map(|pkg| format!("{pkg}.{short}"))
            .filter(|key| {
                !self.db.types_named(key).is_empty()
                    || self.catalog.is_some_and(|known| known(key))
                    || ((key.starts_with("java.") || key.starts_with("javax."))
                        && rivo_java_se::is_platform_type(key))
            });
        let key = stars.next();
        Ok(key.filter(|_| stars.next().is_none()))
    }

    pub(super) fn class(&self, t: &Ty) -> Option<SymbolId> {
        if t.dims > 0 {
            return None;
        }
        if let Some(id) = t.local {
            return Some(id);
        }
        match self.db.types_named(&t.name) {
            [id] => Some(*id),
            [] if !t.name.contains('.') => {
                match self.db.types_named(&format!("java.lang.{}", t.name)) {
                    [id] => Some(*id),
                    _ => None,
                }
            }
            _ => None,
        }
    }
    pub(super) fn class_params(&self, class: SymbolId, ty: &Ty) -> Bindings {
        self.db
            .symbol(class)
            .type_params
            .iter()
            .cloned()
            .zip(ty.args.iter().cloned())
            .collect()
    }
    pub(super) fn immediate_parents(&self, id: SymbolId, ty: &Ty) -> Vec<Ty> {
        let bindings = self.class_params(id, ty);
        let sym = self.db.symbol(id);
        sym.parents
            .iter()
            // A method's start can precede local superclasses declared in the
            // same block. Resolve in the scope of the extending type.
            .map(|p| {
                self.parse_ty(id.file, sym.owner, p, &bindings, sym.at.start, 0)
                    .unwrap_or_default()
            })
            .collect()
    }
    pub(super) fn lineage(&self, ty: &Ty) -> Vec<(SymbolId, Ty, u32)> {
        let mut level = vec![(ty.clone(), 0)];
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
                for parent in self.immediate_parents(class, &ty) {
                    next.push((parent, rank + 1));
                }
                out.push((class, ty, rank));
            }
            level = next;
        }
        out
    }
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
            args: Vec::new(),
            local: None,
        })
    }
}
