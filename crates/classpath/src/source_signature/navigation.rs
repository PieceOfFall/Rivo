//! Compare the erasures of a binary method and a declaration in its
//! attachment. Bind the leftmost name before resolving member types.
//! The parameter's simple name alone cannot identify a source mirror.
use super::erase;
use crate::catalog::Catalog;
use rivo_java_se::descriptor;
use rivo_syntax::{ClassVersion, Symbol, Unit};
use std::collections::HashSet;

pub(crate) struct Signatures<'a> {
    catalog: &'a Catalog,
    unit: &'a Unit,
    level: (u16, bool),
}

impl<'a> Signatures<'a> {
    pub fn new(catalog: &'a Catalog, unit: &'a Unit) -> Self {
        Self {
            catalog,
            unit,
            level: (catalog.sdk_release.unwrap_or(u16::MAX), false),
        }
        .with_version(unit.binary_version)
    }

    pub fn with_version(mut self, version: Option<ClassVersion>) -> Self {
        if let Some(v) = version
            && let Some(release) = v.major.checked_sub(44)
        {
            self.level = (release, release >= 11 && v.minor == u16::MAX);
        }
        self
    }

    // PsiJavaFileBaseImpl.JavaLangClassesFilter applies only to the
    // implicit java.lang import. The class still has to exist in the SDK.
    // Regular and preview levels are ordered within the same release.
    fn implicitly_imported(&self, name: &str) -> bool {
        let minimum = match name {
            "Module" | "ModuleLayer" | "ProcessHandle" => (9, false),
            "Record" => (16, false),
            "WrongThreadException" => (19, false),
            "MatchException" => (21, false),
            "ScopedValue" => (21, true),
            _ => return true,
        };
        self.level >= minimum
    }

    pub fn matches(&self, method: &Symbol, signature: &str) -> bool {
        let Some(mut input) = descriptor::parameters(signature) else {
            return false;
        };
        for param in &method.params {
            let Some(target) = descriptor::take_type(&mut input).and_then(descriptor::decode)
            else {
                return false;
            };
            if !self.parameter(method, &param.ty, &target) {
                return false;
            }
        }
        input.is_empty()
    }

    fn parameter(&self, method: &Symbol, text: &str, expected: &str) -> bool {
        let mut name = erase(text);
        let mut context = Some(method);
        let mut seen = HashSet::new();
        let mut dims = 0;
        // JLS 4.6 erases a variable to the erasure of its leftmost
        // bound. A bound may itself name another type parameter.
        while let Some(s) = context {
            let base = name.trim_end_matches("[]");
            if s.type_params.iter().any(|p| p == base) {
                if seen.len() >= 64 || !seen.insert((s.at.start, base.to_owned())) {
                    return false;
                }
                dims += name.len() - base.len();
                name = erase(self.unit.first_bound(s, base).unwrap_or("java.lang.Object"));
            } else {
                context = s.owner.and_then(|i| self.unit.symbols.get(i as usize));
            }
        }
        let base = name.trim_end_matches("[]");
        let target = expected.trim_end_matches("[]");
        if dims + name.len() - base.len() != expected.len() - target.len() {
            return false;
        }
        if base == target {
            return true;
        }
        let head = base.split('.').next().unwrap();
        let suffix = &base[head.len()..];
        let Some(wanted) = target.strip_suffix(suffix) else {
            return false;
        };
        if wanted.rsplit('.').next() != Some(head) {
            return false;
        }
        let mut owner = method.owner;
        while let Some(local) = owner {
            let class = &self.unit.symbols[local as usize];
            if class.kind.is_type() {
                let outer = self.unit.fqn(local as usize);
                if class.name == head {
                    return wanted == outer;
                }
                if self.declared(Some(local), head) {
                    return wanted == format!("{outer}.{head}");
                }
                // Member types inherited from a class are also in lexical
                // scope. Only count parents actually present in the catalog.
                let mut inherited = None;
                for parent in &class.parents {
                    let raw = erase(parent);
                    let first = raw.split('.').next().unwrap();
                    let tail = &raw[first.len()..];
                    let owner = self
                        .file_type(first, None)
                        .map_or(raw.clone(), |n| format!("{n}{tail}"));
                    let member = format!("{owner}.{head}");
                    if self.catalog.get(&member).is_some() {
                        if inherited.as_ref().is_some_and(|n| n != &member) {
                            return false;
                        }
                        inherited = Some(member);
                    }
                }
                if let Some(found) = inherited {
                    return wanted == found;
                }
            }
            owner = class.owner.filter(|&p| p < local);
        }
        self.file_type(head, Some(wanted))
            .is_some_and(|actual| actual == wanted)
    }

    fn declared(&self, parent: Option<u32>, name: &str) -> bool {
        self.unit
            .symbols
            .iter()
            .any(|s| s.owner == parent && s.kind.is_type() && s.name == name)
    }

    fn file_type(&self, name: &str, target: Option<&str>) -> Option<String> {
        let local = if self.unit.package.is_empty() {
            name.to_owned()
        } else {
            format!("{}.{name}", self.unit.package)
        };
        if self.declared(None, name) {
            return Some(local);
        }
        let mut explicit = self
            .unit
            .imports
            .iter()
            .filter(|i| i.path.rsplit('.').next() == Some(name));
        if let Some(first) = explicit.next() {
            return explicit
                .all(|i| i.path == first.path)
                .then(|| first.path.clone());
        }
        let known = |class: &str| target == Some(class) || self.catalog.get(class).is_some();
        if known(&local) {
            return Some(local);
        }
        let mut paths = self
            .unit
            .imports
            .iter()
            .filter_map(|i| i.path.strip_suffix(".*"))
            .chain(self.implicitly_imported(name).then_some("java.lang"))
            .map(|prefix| format!("{prefix}.{name}"))
            .filter(|candidate| known(candidate));
        let first = paths.next()?;
        paths.all(|path| path == first).then_some(first)
    }
}
