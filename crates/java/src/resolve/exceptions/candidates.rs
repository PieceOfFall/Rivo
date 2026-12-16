//! Cheap, conservative call-site exclusion. These facts belong to the same
//! immutable revision as reference bindings. Catch reachability still needs
//! full overload resolution, since unknown targets can affect that decision.
use super::Resolver;
use crate::{RefId, resolve::arity::ArityCache};
use parking_lot::Mutex;
use rivo_java_se::{descriptor::ArgumentCounts, generics};
use rivo_syntax::UseKind;
use std::collections::HashMap;

const MAX_TYPES: usize = 2_048;
const MAX_KEY_BYTES: usize = 256;

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Checked,
    Unchecked,
    Unknown,
}

#[derive(Clone, Copy)]
struct Classification {
    release: Option<u16>,
    status: Status,
}

#[derive(Default)]
pub(in crate::resolve) struct ExceptionCache {
    counts: ArityCache,
    types: Mutex<HashMap<Box<str>, Classification>>,
}

impl Resolver<'_> {
    /// A negative result rules out a checked exception at this indexed site.
    /// Method reference arity is determined by the target SAM, so retain
    /// every declared argument count until the target has been resolved.
    pub fn may_throw_at(&self, id: RefId) -> bool {
        let site = self.db.reference(id);
        let name = &site.name;
        match site.kind {
            UseKind::Call | UseKind::New => {
                let count = site.args.len();
                generics::may_throw_with_arity(name, count)
                    || self.project_counts(name).contains(count)
            }
            UseKind::MethodRef => self.possible_exception_site(name),
            _ => false,
        }
    }

    pub fn possible_exception_site(&self, name: &str) -> bool {
        generics::may_throw(name) || self.project_counts(name).0 != 0
    }

    fn project_counts(&self, name: &str) -> ArgumentCounts {
        self.db
            .resolution
            .exceptions
            .counts
            .collect(self.db, name, |id| {
                // Unchecked exceptions can be skipped. Keep type variables and
                // declarations with incomplete classpaths as possible matches.
                self.db
                    .unit(id.file)
                    .declared_exceptions(id.local)
                    .iter()
                    .any(|raw| {
                        self.exception_bound(id, raw).is_some()
                            || self.status(id.file, &self.exception_type(id, raw))
                                != Status::Unchecked
                    })
            })
    }

    pub fn checked_exception(&self, file: u32, name: &str) -> bool {
        self.status(file, name) == Status::Checked
    }

    fn status(&self, file: u32, name: &str) -> Status {
        let release = self.db.release(file);
        let cache = &self.db.resolution.exceptions.types;
        if let Some(saved) = cache.lock().get(name).copied()
            && saved.release == release
        {
            return saved.status;
        }
        let status = match self.exception_is_a(file, name, "RuntimeException") {
            Some(true) => Status::Unchecked,
            Some(false) => match self.exception_is_a(file, name, "Error") {
                Some(true) => Status::Unchecked,
                Some(false) if self.exception_is_a(file, name, "Throwable") == Some(true) => {
                    Status::Checked
                }
                _ => Status::Unknown,
            },
            None => Status::Unknown,
        };
        if status != Status::Unknown && name.len() <= MAX_KEY_BYTES {
            let mut store = cache.lock();
            if store.len() < MAX_TYPES {
                store.insert(name.into(), Classification { release, status });
            }
        }
        status
    }
}
