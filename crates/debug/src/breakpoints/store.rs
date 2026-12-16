use super::{
    model::{Entry, Options, Owner, Site, Suspend},
    source,
};
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project, slash};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
pub(super) struct Catalog {
    next: u64,
    pub entries: Vec<Entry>,
}

const MAX_BREAKPOINTS: usize = 4096;
const MAX_BYTES: u64 = 8 * 1024 * 1024;

impl Catalog {
    pub fn upsert(
        &mut self,
        id: Option<&str>,
        site: Site,
        options: Options,
    ) -> Result<(&Entry, bool)> {
        let index = self.entries.iter().position(|row| match id {
            Some(id) => row.id == id,
            None => row.site.same(&site),
        });
        if let Some(i) = index {
            ensure!(
                !matches!(self.entries[i].site, Site::JavaScriptException) || !options.enabled,
                "The JVM debugger does not handle JavaScript exceptions"
            );
            ensure!(
                !self
                    .entries
                    .iter()
                    .enumerate()
                    .any(|(n, other)| n != i && other.site.same(&site)),
                "Another breakpoint already exists at the target"
            );
            let entry = &mut self.entries[i];
            entry.options = options;
            entry.site = site;
            return Ok((entry, false));
        }
        ensure!(id.is_none(), "Unknown breakpoint");
        ensure!(
            self.entries.len() < MAX_BREAKPOINTS,
            "Too many project breakpoints"
        );
        let id = format!("bp#{}", self.next);
        self.next = self
            .next
            .checked_add(1)
            .context("Breakpoint identifier limit reached")?;
        self.entries.push(Entry {
            id,
            site,
            owner: Owner::Agent,
            options,
        });
        Ok((self.entries.last().unwrap(), true))
    }

    pub fn load(p: &Project) -> Result<Self> {
        let path = catalog_file(p)?;
        match fs::File::open(&path) {
            Ok(file) => {
                ensure!(
                    file.metadata()?.len() <= MAX_BYTES,
                    "Breakpoint state exceeds limit"
                );
                let data: Self = serde_json::from_reader(std::io::BufReader::new(file))?;
                ensure!(
                    data.entries.len() <= MAX_BREAKPOINTS,
                    "Too many stored breakpoints"
                );
                Ok(data)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::initial(p),
            Err(e) => Err(e.into()),
        }
    }

    fn initial(p: &Project) -> Result<Self> {
        // IDEA exposes two disabled, non-deletable exception defaults on the
        // reference setup. Only the JVM default can be enabled by this adapter.
        let mut entries = vec![];
        for site in [
            Site::Exception {
                class: None,
                caught: true,
                uncaught: true,
            },
            Site::JavaScriptException,
        ] {
            entries.push(Entry {
                id: format!("default-{}", site.kind()),
                site,
                owner: Owner::User,
                options: Options {
                    enabled: false,
                    ..Options::default()
                },
            });
        }
        if let Some(text) = p.snapshot(".idea/workspace.xml")? {
            let document =
                roxmltree::Document::parse(&text).context("Invalid .idea/workspace.xml")?;
            for item in document
                .descendants()
                .filter(|n| n.has_tag_name("line-breakpoint"))
            {
                if entries.len() >= MAX_BREAKPOINTS {
                    break;
                }
                let child = |name: &str| {
                    item.children()
                        .find(|n| n.has_tag_name(name))
                        .and_then(|n| n.text())
                };
                let Some(location) = child("url") else {
                    continue;
                };
                let Some(line) = child("line")
                    .and_then(|v| v.parse::<u32>().ok())
                    .and_then(|v| v.checked_add(1))
                else {
                    continue;
                };
                let raw = location
                    .strip_prefix("file://$PROJECT_DIR$/")
                    .unwrap_or(location);
                let Ok(path) = p.resolve_uri(raw) else {
                    continue;
                };
                let lang = match rivo_syntax::Lang::for_path(&path) {
                    Some(lang) => lang,
                    None => continue,
                };
                let path = slash(&path);
                let uri = source::uri(p, &path)?;
                let site = Site::Line {
                    path,
                    uri,
                    line,
                    kotlin: lang == rivo_syntax::Lang::Kotlin,
                };
                if entries.iter().any(|b| b.site.same(&site)) {
                    continue;
                }
                let options = Options {
                    enabled: item.attribute("enabled") != Some("false"),
                    suspend_policy: match item.attribute("suspend") {
                        Some("THREAD") => Suspend::Thread,
                        Some("NONE") => Suspend::None,
                        _ => Suspend::All,
                    },
                    condition: child("condition").map(str::to_owned),
                    log_expression: child("log-expression").map(str::to_owned),
                    is_log_message: item.attribute("log-message") == Some("true"),
                    ..Default::default()
                };
                entries.push(Entry {
                    id: format!("user#{}", entries.len() - 1),
                    site,
                    options,
                    owner: Owner::User,
                });
            }
        }
        Ok(Self { next: 1, entries })
    }
}

fn catalog_file(p: &Project) -> Result<PathBuf> {
    Ok(p.cache_dir()?.join("breakpoints-v1.json"))
}

pub(super) fn write<T>(
    p: &Project,
    budget: &Budget,
    apply: impl FnOnce(&mut Catalog) -> Result<T>,
) -> Result<T> {
    let path = catalog_file(p)?;
    let lock_path = path.with_extension("lock");
    let _lock = loop {
        budget.check()?;
        match rivo_core::ExclusiveLock::try_open(&lock_path) {
            Ok(lock) => break lock,
            Err(std::fs::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(5))
            }
            Err(e) => return Err(e.into()),
        }
    };
    let mut catalog = Catalog::load(p)?;
    let result = apply(&mut catalog)?;
    budget.check()?;
    save(&path, &catalog)?;
    Ok(result)
}

fn save(path: &Path, catalog: &Catalog) -> Result<()> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().context("Invalid state directory")?)?;
    serde_json::to_writer(tmp.as_file_mut(), catalog)?;
    ensure!(
        tmp.as_file().metadata()?.len() <= MAX_BYTES,
        "Breakpoint data exceeds limit"
    );
    tmp.persist(path)?;
    Ok(())
}
