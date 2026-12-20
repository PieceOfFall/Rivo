//! Read the declaration table of the exact binary paired with a source
//! entry. This includes private members and the JVM declaration order.
//! The cache belongs to a single quick-documentation request.
use super::{Budget, Catalog, Result, Unit, decode_descriptor_params, qualify_in, scope::Scope};
use crate::classfile;
use anyhow::{Context, ensure};
use rivo_java::documentation::{DeclarationComment, DocClass, DocLibrary, DocMethod};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

#[derive(Default)]
struct Cache {
    classes: HashMap<String, Option<Arc<DocClass>>>,
    bytes: usize,
}

impl Cache {
    fn charge(&mut self, bytes: usize) -> Result<()> {
        self.bytes = self.bytes.saturating_add(bytes);
        ensure!(
            self.bytes <= 16 * 1024 * 1024,
            "Javadoc declaration data exceeds 16 MiB"
        );
        Ok(())
    }
}

pub(crate) struct Library<'a> {
    catalog: Option<&'a Catalog>,
    sdk: &'a crate::sdk_sources::Sources,
    budget: &'a Budget,
    cache: RefCell<Cache>,
    scope: Option<&'a Scope<'a>>,
}

impl<'a> Library<'a> {
    pub fn new(
        catalog: Option<&'a Catalog>,
        sdk: &'a crate::sdk_sources::Sources,
        budget: &'a Budget,
    ) -> Self {
        Self {
            catalog,
            sdk,
            budget,
            cache: RefCell::default(),
            scope: None,
        }
    }

    pub(super) fn in_scope(mut self, scope: &'a Scope<'a>) -> Self {
        self.scope = Some(scope);
        self
    }

    fn visible(&self, catalog: &Catalog, name: &str) -> bool {
        catalog.get(name).is_some_and(|loc| {
            catalog.archives.roots[loc.root].sdk() || self.scope.is_none_or(|s| s.contains(name))
        })
    }

    fn read(&self, owner: &str, cache: &mut Cache) -> Result<Option<Arc<DocClass>>> {
        let Some(catalog) = self.catalog else {
            return Ok(None);
        };
        let mut top = owner;
        let source = loop {
            if let Some(loc) = catalog.get(top) {
                break loc;
            }
            let Some((outer, _)) = top.rsplit_once('.') else {
                return Ok(None);
            };
            top = outer;
        };
        // A second module can provide the same binary name. Read the
        // first matching archive on this compile path, even if the global
        // search catalog found a source attachment in another module.
        let (archives, loc) = if let Some(scope) = self.scope
            && !catalog.archives.roots[source.root].sdk()
        {
            let Some(index) = scope.index() else {
                return Ok(None);
            };
            (&index.archives, index.locate(owner))
        } else {
            (
                &catalog.archives,
                catalog
                    .indexed_binary(owner, source)
                    .or_else(|| (top == owner && source.binary()).then(|| source.clone())),
            )
        };
        let Some(loc) = loc else { return Ok(None) };
        let Ok(bytes) = archives.content(&loc, self.budget) else {
            self.budget.check()?;
            return Ok(None);
        };
        cache.charge(bytes.len())?;
        let Ok((header, members, details)) = classfile::view::parse(&bytes) else {
            return Ok(None);
        };
        if header.name.replace(['/', '$'], ".") != owner {
            return Ok(None);
        }
        let mut class = DocClass {
            interface: header.flags & 0x0200 != 0,
            signature: header.signature.map(str::to_owned),
            ..DocClass::default()
        };
        for parent in &header.parents {
            cache.charge(parent.len())?;
            class.parents.push(parent.replace(['/', '$'], "."));
        }
        for (n, m) in members.iter().enumerate() {
            if n % 128 == 0 {
                self.budget.check()?;
            }
            cache.charge(
                m.name.len() + m.descriptor.len() + m.signature.map_or(0, str::len) + 128,
            )?;
            if !m.descriptor.starts_with('(') {
                let value = details
                    .members
                    .get(n)
                    .and_then(|m| m.constant)
                    .and_then(|i| details.doc_literal(i, m.descriptor));
                cache.charge(value.as_ref().map_or(0, String::len))?;
                class.fields.insert(m.name.to_owned(), value);
                continue;
            }
            if m.flags & 0x0040 != 0 {
                continue;
            }
            let Some(parameters) = decode_descriptor_params(m.descriptor) else {
                continue;
            };
            cache.charge(parameters.len() * 32)?;
            let name = if m.name == "<init>" {
                owner
                    .rsplit('.')
                    .next()
                    .context("Missing constructor owner")?
            } else {
                m.name
            };
            let mut ellipsis = m.varargs;
            if ellipsis
                && let Some(signature) = m.signature.and_then(rivo_java_se::generics::parse_method)
                && let Some(last) = signature.inputs.last()
            {
                // TypeConversionUtil keeps the original PsiEllipsisType
                // only if erasure leaves its component untouched.
                ellipsis = !last.variable
                    && last.arguments.is_empty()
                    && last.qualifiers.iter().all(|q| q.arguments.is_empty());
            }
            class.methods.push(DocMethod {
                descriptor: m.descriptor.to_owned(),
                flags: m.flags,
                name: name.to_owned(),
                parameters,
                ellipsis,
                signature: m.signature.map(str::to_owned),
            });
        }
        Ok(Some(Arc::new(class)))
    }
}

impl DocLibrary for Library<'_> {
    fn pure_platform_call(&self, method: &rivo_java::ApiMethod) -> Result<bool> {
        let Some(catalog) = self.catalog else {
            return Ok(false);
        };
        let mut bytes_read = 0usize;
        classfile::purity::proves_pure(method, self.budget, |owner| {
            let Some(loc) = catalog
                .get(owner)
                .and_then(|source| catalog.indexed_binary(owner, source))
            else {
                return Ok(None);
            };
            if !catalog.archives.roots[loc.root].sdk() {
                return Ok(None);
            }
            let Ok(bytes) = catalog.archives.content(&loc, self.budget) else {
                self.budget.check()?;
                return Ok(None);
            };
            bytes_read = bytes_read.saturating_add(bytes.len());
            Ok((bytes_read <= 4 * 1024 * 1024).then_some(bytes))
        })
    }

    fn qualify(&self, unit: &Unit, name: &str) -> Option<String> {
        let catalog = self.catalog?;
        let mut targets = qualify_in(unit, name, |n| self.visible(catalog, n));
        if targets.len() == 1 {
            return targets.pop_first();
        }
        // A modular SDK has one source file for a top-level class and
        // all its nested classes. Confirm the nested binary exists.
        let (outer, nested) = name.rsplit_once('.')?;
        let mut owners = qualify_in(unit, outer, |n| self.visible(catalog, n));
        if owners.len() != 1 {
            return None;
        }
        let qualified = format!("{}.{nested}", owners.pop_first()?);
        self.declaration(&qualified)
            .ok()
            .flatten()
            .map(|_| qualified)
    }

    fn source_visible(&self, file: u32) -> Result<bool> {
        self.scope
            .map_or(Ok(true), |scope| scope.source_visible(file))
    }

    fn package(&self, name: &str) -> bool {
        self.catalog.is_some_and(|c| c.classes.has_package(name))
    }

    fn comment(
        &self,
        owner: &str,
        method: Option<&DocMethod>,
    ) -> Result<Option<DeclarationComment>> {
        self.budget.check()?;
        let Some(catalog) = self.catalog else {
            return Ok(None);
        };
        let mut primary = owner;
        let location = loop {
            if let Some(loc) = catalog.get(primary) {
                break loc;
            }
            let Some((outer, _)) = primary.rsplit_once('.') else {
                return Ok(None);
            };
            primary = outer;
        };
        let extract = |unit: &Unit, text: &str| -> Option<DeclarationComment> {
            let class = unit
                .symbols
                .iter()
                .enumerate()
                .find(|(i, s)| s.kind.is_type() && unit.fqn(*i) == owner)?
                .0;
            let selected = if let Some(method) = method {
                let signatures = crate::source_signature::Signatures::new(catalog, unit);
                unit.symbols.iter().find(|candidate| {
                    candidate.owner == Some(class as u32)
                        && candidate.kind == rivo_syntax::Kind::Method
                        && candidate.name == method.name
                        && signatures.matches(candidate, &method.descriptor)
                })?
            } else {
                &unit.symbols[class]
            };
            let raw = rivo_syntax::javadoc::attached(
                unit,
                text,
                selected.extent.start as usize,
                catalog.sdk_release,
            )?;
            Some(DeclarationComment {
                parameters: selected.params.iter().map(|p| p.name.clone()).collect(),
                type_parameters: selected.type_params.clone(),
                raw,
            })
        };
        if catalog.archives.roots[location.root].sdk() {
            if let Some(doc) = self.sdk.read(primary, self.budget)? {
                return Ok(extract(&doc.unit, &doc.text));
            }
            return Ok(None);
        }
        if location.binary() {
            return Ok(None);
        }
        let Ok(bytes) = catalog.archives.content(location, self.budget) else {
            self.budget.check()?;
            return Ok(None);
        };
        self.cache.borrow_mut().charge(bytes.len())?;
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return Ok(None);
        };
        let unit = rivo_syntax::parse_library(rivo_syntax::Lang::Java, text, self.budget)?;
        Ok(extract(&unit, text))
    }

    fn declaration(&self, owner: &str) -> Result<Option<Arc<DocClass>>> {
        self.budget.check()?;
        let mut cache = self.cache.borrow_mut();
        if let Some(old) = cache.classes.get(owner) {
            return Ok(old.clone());
        }
        ensure!(cache.classes.len() < 256, "Javadoc owner limit exceeded");
        cache.charge(owner.len())?;
        let decl = self.read(owner, &mut cache)?;
        cache.classes.insert(owner.to_owned(), decl.clone());
        Ok(decl)
    }
}
