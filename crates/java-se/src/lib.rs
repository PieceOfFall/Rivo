//! Minimum release checks work with only a project JDK 8 installed.
pub mod annotations;
pub mod generics;
mod inheritance;
pub use inheritance::{is_platform_type, member_type_owners, reference_assignable};
mod table;
use table::Signatures;
pub mod descriptor;
mod overloads;
use anyhow::{Context, Result};
use parking_lot::Mutex;
use rivo_core::Budget;
use std::{
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

/// The embedded signatures are immutable and identical for all projects.
/// Keep the lazily expanded shards shared across resolvers and inspections.
static COMMON: LazyLock<Platform> = LazyLock::new(|| Platform {
    cache: Arc::default(),
});
#[derive(Clone)]
pub struct Platform {
    cache: Arc<Mutex<Option<(Instant, Signatures)>>>,
}

impl Default for Platform {
    fn default() -> Self {
        COMMON.clone()
    }
}

#[derive(Default)]
struct Member {
    first: Option<u16>,
    methods: Vec<Method>,
}

#[derive(Clone)]
struct Method {
    args: usize,
    varargs: bool,
    since: u16,
    descriptor: Arc<str>,
}

impl Member {
    fn observe(&mut self, raw: &str, release: u16) {
        self.first = Some(self.first.map_or(release, |v| v.min(release)));
        let descriptor = raw.strip_prefix('*').unwrap_or(raw);
        if let Some(args) = descriptor::arity(descriptor) {
            self.methods.push(Method {
                args,
                varargs: raw.starts_with('*'),
                since: release,
                descriptor: descriptor.into(),
            });
        }
    }

    fn availability(&self, arity: Option<usize>) -> Option<Availability> {
        let Some(n) = arity else {
            return self.first.map(Availability::new);
        };
        let mut matches = self
            .methods
            .iter()
            .filter(|m| m.args == n || (m.varargs && n >= m.args.saturating_sub(1)));
        let choices = matches.clone();
        let first = matches.next()?;
        let mut mixed = false;
        let mut earliest = first.since;
        let mut result = first.return_descriptor();
        for other in matches {
            mixed |= other.since != first.since;
            earliest = earliest.min(other.since);
            if result != other.return_descriptor() {
                result = None;
            }
        }
        let descriptor = result.map(Arc::from);
        let result = result
            .and_then(|ty| ty.strip_prefix('L')?.strip_suffix(';'))
            .filter(|ty| ty.starts_with("java/") || ty.starts_with("javax/"))
            .map(|ty| ty.replace(['/', '$'], "."));
        Some(Availability {
            descriptor,
            release: earliest,
            overloads: if mixed {
                choices.cloned().collect()
            } else {
                Vec::new()
            },
            result,
        })
    }
}

impl Method {
    fn return_descriptor(&self) -> Option<&str> {
        self.descriptor.rsplit_once(')').map(|(_, v)| v)
    }
}

pub struct Availability {
    pub release: u16,
    descriptor: Option<Arc<str>>,
    /// Present only when all applicable JVM descriptors agree on the
    /// same erased reference return type.
    pub result: Option<String>,
    overloads: Vec<Method>,
}
impl Availability {
    fn new(release: u16) -> Self {
        Self {
            release,
            descriptor: None,
            result: None,
            overloads: vec![],
        }
    }
}

impl Platform {
    pub fn since(&self, class: &str, member: Option<&str>, budget: &Budget) -> Result<Option<u16>> {
        Ok(self.lookup(class, member, None, budget)?.map(|v| v.release))
    }
    pub fn method(
        &self,
        class: &str,
        name: &str,
        arity: usize,
        budget: &Budget,
    ) -> Result<Option<Availability>> {
        self.lookup(class, Some(name), Some(arity), budget)
    }
    fn lookup(
        &self,
        class: &str,
        member: Option<&str>,
        arity: Option<usize>,
        budget: &Budget,
    ) -> Result<Option<Availability>> {
        budget.check()?;
        if !class.starts_with("java.") && !class.starts_with("javax.") {
            return Ok(None);
        }
        let mut cache = self
            .cache
            .try_lock_for(budget.remaining())
            .context("Platform signatures busy")?;
        if cache.is_none() {
            *cache = Some((Instant::now(), Signatures::load()?));
        }
        let (time, signatures) = cache.as_mut().unwrap();
        *time = Instant::now();
        signatures.since(class, member, arity, budget)
    }
    pub fn release_if_idle(&self, duration: Duration) {
        if let Some(mut cache) = self.cache.try_lock()
            && cache
                .as_ref()
                .is_some_and(|(time, _)| time.elapsed() >= duration)
        {
            *cache = None
        }
    }
}

/// A source resolver may use the return type only when all same-arity
/// overloads, including varargs, agree. A possible erased type parameter
/// (Object) does not supply enough evidence to select another overload.
pub fn inferred_return(class: &str, name: &str, arity: usize) -> Option<String> {
    let method = COMMON
        .method(class, name, arity, &Budget::seconds(1))
        .ok()??;
    let raw = method.descriptor.as_deref()?;
    let base = raw.trim_start_matches('[');
    if matches!(base, "V" | "Ljava/lang/Object;") {
        return None;
    }
    descriptor::decode(raw)
}
