//! Look up a raw name once per enclosing type in this snapshot. Type
//! variables, local classes, array dimensions and generic arguments are
//! resolved separately by the caller and never enter this cache.
use super::{Lookup, Resolver, implicit_java_name};
use crate::SymbolId;
use parking_lot::Mutex;
use rivo_syntax::Lang;
use std::hash::{BuildHasher, RandomState};

const SHARDS: usize = 32;
const SLOTS: usize = 256;
const MAX_BYTES: usize = 192;

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct Scope {
    file: u32,
    enclosing: Option<usize>,
    inherit: bool,
}

struct Entry {
    scope: Scope,
    short: Box<str>,
    qualified: Option<Box<str>>,
}

type Page = [Option<Entry>; SLOTS];

#[derive(Default)]
pub(in crate::resolve) struct Cache {
    seed: RandomState,
    pages: [Mutex<Option<Box<Page>>>; SHARDS],
}

impl Cache {
    fn lookup(
        &self,
        scope: Scope,
        short: &str,
        resolve: impl FnOnce() -> Lookup<Option<String>>,
    ) -> Lookup<Option<String>> {
        if short.len() > MAX_BYTES {
            return resolve();
        }
        let key = self.seed.hash_one((scope, short)) as usize;
        let page = &self.pages[key % SHARDS];
        let slot = (key / SHARDS) % SLOTS;
        // The hash only picks a slot. Check the complete key even when
        // reusing a miss, and never hold a lock while resolving parents.
        if let Some(e) = page
            .lock()
            .as_ref()
            .and_then(|entries| entries[slot].as_ref())
            && e.scope == scope
            && &*e.short == short
        {
            return Ok(e.qualified.as_deref().map(str::to_owned));
        }
        let result = resolve()?;
        if result.as_ref().is_none_or(|value| value.len() <= MAX_BYTES) {
            let item = Entry {
                scope,
                short: short.into(),
                qualified: result.as_deref().map(Box::from),
            };
            let mut guard = page.lock();
            let entries = guard.get_or_insert_with(|| Box::new(std::array::from_fn(|_| None)));
            entries[slot] = Some(item);
        }
        Ok(result)
    }
}

impl Resolver<'_> {
    pub(super) fn qualify_in(
        &self,
        file: u32,
        owner: Option<u32>,
        short: &str,
        inherit: bool,
    ) -> Lookup<Option<String>> {
        let scope = Scope {
            file,
            enclosing: self.db.unit(file).enclosing_type(owner),
            inherit,
        };
        let resolve =
            || self.lookup_name(scope, short, &|name| self.catalog.is_some_and(|f| f(name)));
        // Two temporary classpaths may use the same underlying snapshot.
        if self.catalog.is_some() {
            resolve()
        } else {
            self.db.resolution.names.lookup(scope, short, resolve)
        }
    }

    /// PsiAnnotation.getQualifiedName preserves a fully qualified spelling.
    /// Short names require an actual declaration in this file's resolve scope,
    /// even when the source has an explicit import.
    pub(crate) fn annotation_fqn(
        &self,
        file: u32,
        owner: Option<u32>,
        name: &str,
        known: &dyn Fn(&str) -> bool,
    ) -> Option<String> {
        if name.contains('.') {
            return Some(name.to_owned());
        }
        let scope = Scope {
            file,
            enclosing: self.db.unit(file).enclosing_type(owner),
            inherit: true,
        };
        let fqn = self.lookup_name(scope, name, known).ok()??;
        (!self.db.types_named(&fqn).is_empty() || known(&fqn)).then_some(fqn)
    }

    fn lookup_name(
        &self,
        scope: Scope,
        short: &str,
        known: &dyn Fn(&str) -> bool,
    ) -> Lookup<Option<String>> {
        let Scope {
            file,
            enclosing,
            inherit,
        } = scope;
        let unit = self.db.unit(file);
        let prefix = short.split('.').next().unwrap_or(short);
        let rest = &short[prefix.len()..];
        let mut current = enclosing;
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
                || known(&local)
                || ((local.starts_with("java.") || local.starts_with("javax."))
                    && rivo_java_se::is_platform_type(&local))
            {
                return Ok(Some(local));
            }
        }
        if !self.db.types_named(short).is_empty() {
            return Ok(Some(short.into()));
        }
        if let Some(class) = enclosing {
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
                    || known(key)
                    || ((key.starts_with("java.") || key.starts_with("javax."))
                        && rivo_java_se::is_platform_type(key))
            });
        // A type-on-demand import and a static-on-demand import may
        // contribute the very same member class. Only a different FQN
        // creates a second candidate at this precedence.
        Ok(stars
            .next()
            .filter(|first| stars.all(|name| unit.lang == Lang::Java && name == *first)))
    }
}
