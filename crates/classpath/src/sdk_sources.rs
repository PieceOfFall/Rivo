//! Lazily read a single source from a JDK 8 or modular SDK without building
//! the entire project's search catalog. The archive handle follows the same
//! generation and idle release rules as the compile classpath.
use crate::{archive, roots::MAX_ARCHIVE};
use anyhow::{Context, Result};
use parking_lot::Mutex;
use rivo_core::{Budget, FileStamp, Project};
use rivo_syntax::{Lang, Unit};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

/// The parser's byte positions are always relative to this exact text.
pub(crate) struct Document {
    pub archive: PathBuf,
    pub entry: String,
    pub unit: Arc<Unit>,
    pub text: String,
}

impl Document {
    pub fn path(&self, project: &Project) -> String {
        format!(
            "{}!/{}",
            crate::declarations::relative(project.root(), &self.archive),
            self.entry
        )
    }
}

struct Open {
    path: PathBuf,
    stamp: FileStamp,
    jar: archive::Archive,
    last: Instant,
    docs: HashMap<String, Arc<Document>>,
    bytes: usize,
    symbols: usize,
}

#[derive(Default)]
pub(crate) struct Sources(Mutex<Option<Open>>);

impl Sources {
    pub fn release_if_idle(&self, idle: Duration) {
        if let Some(mut slot) = self.0.try_lock()
            && slot
                .as_ref()
                .is_some_and(|open| open.last.elapsed() >= idle)
        {
            *slot = None;
        }
    }

    pub fn read(&self, owner: &str, budget: &Budget) -> Result<Option<Arc<Document>>> {
        budget.check()?;
        let Some(home) = crate::java_home() else {
            return Ok(None);
        };
        let sdk = Project::open(&home)?;
        let Some((path, stamp)) = ["lib/src.zip", "src.zip"].into_iter().find_map(|path| {
            sdk.stamp(path, MAX_ARCHIVE)
                .ok()
                .map(|stamp| (home.join(path), stamp))
        }) else {
            return Ok(None);
        };
        let mut guard = self
            .0
            .try_lock_for(budget.remaining())
            .context("SDK source busy")?;
        if !guard
            .as_ref()
            .is_some_and(|active| active.path == path && active.stamp == stamp)
        {
            let Ok(jar) = archive::open(&sdk, &path) else {
                budget.check()?;
                return Ok(None);
            };
            *guard = Some(Open {
                path,
                stamp,
                jar,
                last: Instant::now(),
                docs: HashMap::new(),
                bytes: 0,
                symbols: 0,
            });
        }
        let Some(active) = guard.as_mut() else {
            return Ok(None);
        };
        active.last = Instant::now();
        if let Some(doc) = active.docs.get(owner) {
            return Ok(Some(doc.clone()));
        }
        let entry = format!("{}.java", owner.replace('.', "/"));
        archive::validate(&entry)?;
        let jar = &mut active.jar;
        let base = format!("java.base/{entry}");
        let name = if jar.index_for_name(&entry).is_some() {
            entry
        } else if jar.index_for_name(&base).is_some() {
            base
        } else {
            let mut found = None;
            for (n, name) in jar.file_names_raw().enumerate() {
                if n % 1024 == 0 {
                    budget.check()?;
                }
                if let Ok(s) = std::str::from_utf8(name)
                    && let Some((module, file)) = s.split_once('/')
                    && module.contains('.')
                    && file == entry
                {
                    found = Some(s.to_owned());
                    break;
                }
            }
            let Some(name) = found else {
                return Ok(None);
            };
            name
        };
        let Ok(data) = archive::read(jar, &name, budget) else {
            budget.check()?;
            return Ok(None);
        };
        if data.len() > 1 << 20 {
            return Ok(None);
        }
        let Ok(text) = String::from_utf8(data) else {
            return Ok(None);
        };
        let mut unit = rivo_syntax::parse(Lang::Java, &text, budget)?;
        unit.discard_references();
        let symbols = unit.symbols.len();
        if symbols > 8192 {
            return Ok(None);
        }
        if active.docs.len() >= 64
            || active.bytes + text.len() > 8 << 20
            || active.symbols + symbols > 32_768
        {
            active.docs.clear();
            active.bytes = 0;
            active.symbols = 0;
        }
        budget.check()?;
        active.bytes += text.len();
        active.symbols += symbols;
        let doc = Arc::new(Document {
            archive: active.path.clone(),
            entry: name,
            unit: Arc::new(unit),
            text,
        });
        active.docs.insert(owner.to_owned(), doc.clone());
        Ok(Some(doc))
    }
}
