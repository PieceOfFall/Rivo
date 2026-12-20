use crate::{
    archive::{self, Location},
    roots::{self, Kind, Root},
};
use anyhow::{Context, Result, ensure};
use parking_lot::Mutex;
use rivo_core::{Budget, Project};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) struct Catalog {
    pub archives: archive::Set,
    pub classes: crate::names::Names,
    pub skipped: usize,
    pub sdk_sources: bool,
    pub sdk_release: Option<u16>,
    pub resources: crate::resources::Resources,
    pub members: crate::members::Tables,
    pub call_names: crate::members::CallNames,
    pub windows: Mutex<std::collections::HashMap<String, crate::members::ArchiveWindow>>,
    pub standalone: BTreeSet<String>,
    /// Ordinary dependencies with both a top-level source and a binary.
    /// The source wins the path lookup. Strict navigation still needs the
    /// compiled declarations when the attached revision differs.
    pub library_binaries: BTreeMap<String, Location>,
    /// Java 8 src.zip also includes tools for other runtime images.
    pub sdk_unpaired: BTreeSet<String>,
    /// Most paired Java 8 sources come from rt.jar. Keep the actual root
    /// for the rest (e.g. JSSE, JCE and extension archives).
    pub sdk_origins: BTreeMap<String, usize>,
}

impl Catalog {
    fn build(roots: Vec<Root>, budget: &Budget) -> Result<Self> {
        let mut classes: BTreeMap<String, Location> = BTreeMap::new();
        let mut standalone = BTreeSet::new();
        let mut library_binaries = BTreeMap::new();
        let mut sdk_unpaired = BTreeSet::new();
        let mut sdk_origins = BTreeMap::new();
        let legacy = roots.iter().any(|root| root.kind == Kind::SdkJar);
        let mut resources = crate::resources::Resources::default();
        let mut skipped = 0;
        let mut names = 0usize;
        let mut handles = VecDeque::new();
        let mut sdk_sources = false;
        for (id, root) in roots.iter().enumerate() {
            budget.check()?;
            if sdk_sources && matches!(root.kind, Kind::Jmod(_) | Kind::Image) {
                continue;
            }
            let Ok(archive) = archive::load(root, budget) else {
                skipped += 1;
                continue;
            };
            let sdk_src = matches!(root.kind, Kind::SdkSources);
            let metadata = matches!(root.kind, Kind::Standard)
                && !root.path.to_string_lossy().ends_with("-sources.jar");
            for (index, raw) in archive.file_names_raw().enumerate() {
                if index % 1024 == 0 {
                    budget.check()?
                }
                let Ok(entry) = std::str::from_utf8(raw) else {
                    continue;
                };
                if entry.ends_with('/') || entry.len() > 2048 {
                    continue;
                }
                if entry.starts_with("META-INF/") || entry.starts_with("BOOT-INF/classes/META-INF/")
                {
                    if metadata {
                        resources.record(id, entry);
                    }
                    continue;
                }
                let path = match &root.kind {
                    Kind::Jmod(_) => entry.strip_prefix("classes/").unwrap_or(entry),
                    Kind::SdkSources | Kind::Image => entry
                        .split_once('/')
                        .filter(|(module, _)| module.contains('.'))
                        .map_or(entry, |(_, path)| path),
                    _ => entry.strip_prefix("BOOT-INF/classes/").unwrap_or(entry),
                };
                let Some(stem) = path
                    .strip_suffix(".class")
                    .or_else(|| path.strip_suffix(".java"))
                    .or_else(|| path.strip_suffix(".kt"))
                else {
                    continue;
                };
                if stem.ends_with("module-info")
                    || stem.ends_with("package-info")
                    || stem
                        .rsplit('$')
                        .next()
                        .is_some_and(|part| part.starts_with(|ch: char| ch.is_ascii_digit()))
                {
                    continue;
                }
                let name = stem.replace(['/', '$'], ".");
                let is_binary = entry.ends_with(".class");
                if is_binary {
                    if root.kind == Kind::SdkJar
                        && sdk_unpaired.remove(&name)
                        && !root.path.ends_with("jre/lib/rt.jar")
                    {
                        sdk_origins.insert(name.clone(), id);
                    }
                    if !standalone.is_empty() {
                        standalone.remove(&name);
                    }
                } else if matches!(root.kind, Kind::Standard | Kind::Test)
                    && !classes.contains_key(&name)
                {
                    standalone.insert(name.clone());
                }
                if !root.sdk()
                    && let Some(old) = classes.get(&name)
                    && !roots[old.root].sdk()
                    && old.binary() != is_binary
                    && !library_binaries.contains_key(&name)
                    && (entry.ends_with(".java") || old.entry.ends_with(".java"))
                {
                    let binary = if is_binary {
                        Location {
                            root: id,
                            entry: entry.to_owned(),
                        }
                    } else {
                        old.clone()
                    };
                    names += name.len() + binary.entry.len();
                    ensure!(names <= 64 * 1024 * 1024, "Dependency index exceeds limits");
                    library_binaries.insert(name.clone(), binary);
                }
                if classes
                    .get(&name)
                    .is_some_and(|loc| !loc.binary() || is_binary)
                {
                    continue;
                }
                if legacy && sdk_src && entry.ends_with(".java") {
                    sdk_unpaired.insert(name.clone());
                }
                names += name.len() + entry.len();
                ensure!(
                    classes.len() < 400_000 && names <= 64 * 1024 * 1024,
                    "Dependency index exceeds limits"
                );
                classes.insert(
                    name,
                    Location {
                        root: id,
                        entry: entry.to_owned(),
                    },
                );
                sdk_sources |= sdk_src;
            }
            if sdk_src {
                handles.push_back((id, archive));
            }
        }
        Ok(Self {
            archives: archive::Set::new(roots, handles),
            resources,
            members: Default::default(),
            windows: Default::default(),
            call_names: Default::default(),
            standalone,
            library_binaries,
            sdk_unpaired,
            sdk_origins,
            classes: crate::names::Names::new(classes),
            skipped,
            sdk_sources,
            sdk_release: rivo_toolchain::jdk::java_home()
                .and_then(|home| rivo_toolchain::jdk::major(&home)),
        })
    }

    pub fn get(&self, name: &str) -> Option<&Location> {
        self.classes.get(name)
    }
}

#[derive(Default)]
pub(super) struct Cached {
    entry: Option<(Instant, Arc<Catalog>)>,
    pub maven: crate::maven::Cache,
    pub compile: crate::checks::Cache,
}
#[derive(Default, Clone)]
pub struct Libraries {
    pub(super) cached: Arc<Mutex<Cached>>,
    pub platform: crate::Platform,
    pub(super) calls: Arc<crate::calls::CallCache>,
    pub(super) snippets: Arc<rivo_java::SnippetCalls>,
    pub(super) sdk: Arc<crate::sdk_sources::Sources>,
}

impl Libraries {
    pub(super) fn index(&self, p: &Project, budget: &Budget) -> Result<Arc<Catalog>> {
        budget.check()?;
        let mut cache = self
            .cached
            .try_lock_for(budget.remaining())
            .context("Indexing libraries timed out")?;
        let roots = roots::discover(p, &mut cache.maven, budget)?;
        if let Some((last, old)) = &mut cache.entry
            && old.archives.matches(&roots)
        {
            *last = Instant::now();
            return Ok(old.clone());
        }
        let new = Arc::new(Catalog::build(roots, budget)?);
        cache.entry = Some((Instant::now(), new.clone()));
        Ok(new)
    }

    pub fn release_if_idle(&self, duration: Duration) {
        self.platform.release_if_idle(duration);
        self.sdk.release_if_idle(duration);
        self.calls.release_if_idle(duration);
        if let Some(mut cache) = self.cached.try_lock() {
            cache.maven.release_if_idle(duration);
            cache.compile.release_if_idle(duration);
            if cache
                .entry
                .as_ref()
                .is_some_and(|(last, _)| last.elapsed() >= duration)
            {
                cache.entry = None;
            }
        }
    }
}
