//! SDK sources, dependency archives and bytecode inspection. Reading a file
//! does not resolve dependencies online, launch a project or load its classes.
mod archive;
mod calls;
mod catalog;
mod checks;
pub use checks::{
    CheckClasspath, DocAccess, DocLinks, DocResolution, MemberHierarchy, RuntimeScope, ValueError,
};
mod classfile;
pub use classfile::executable_lines;
mod compiled;
pub use compiled::CompiledInfo;
mod declarations;
mod decompile;
mod documentation;
mod gradle;
mod jimage;
mod maven;
mod members;
mod names;
#[cfg(feature = "sdk-index-builder")]
pub use classfile::{StableApi, stable_api};
pub use rivo_java_se::{Availability, Platform};
mod resources;
pub use resources::Metadata;
mod roots;
mod sdk_docs;
mod sdk_sources;
mod search;
mod source_signature;
use anyhow::{Context, Result, bail, ensure};
use archive::Location;
pub use catalog::Libraries;
use rivo_core::{Budget, MAX_FILE_BYTES, Project};
use rivo_toolchain::commands::java_home;
use roots::Kind;
use std::path::{Path, PathBuf};

use rivo_toolchain::maven::repository as maven_repository;

pub enum Content {
    Source(String),
    Class(Vec<u8>),
}
impl Content {
    fn load(path: &str, bytes: Vec<u8>) -> Result<Self> {
        if path.ends_with(".class") {
            return Ok(Self::Class(bytes));
        }
        let is_source = path.ends_with(".java") || path.ends_with(".kt") || path.ends_with(".kts");
        ensure!(is_source || !bytes.contains(&0), "Binary file");
        Ok(Self::Source(
            String::from_utf8(bytes).context("File is not UTF-8")?,
        ))
    }
    pub async fn render(self, budget: &Budget) -> Result<String> {
        match self {
            Self::Source(s) => Ok(s),
            Self::Class(bytes) => decompile::java(bytes, budget).await,
        }
    }
}

fn file_path(raw: &str) -> Result<PathBuf> {
    if raw.starts_with("file:") {
        url::Url::parse(raw)?
            .to_file_path()
            .map_err(|_| anyhow::anyhow!("Invalid file URL"))
    } else {
        Ok(PathBuf::from(raw))
    }
}

// IDEA sometimes serializes a module image as a project-relative SDK path.
// Resolve components lexically and compare with configured roots only. Never
// follow a caller-supplied filesystem path outside the project.
fn absolute(project: &Project, path: &Path) -> PathBuf {
    use std::path::Component;
    let mut normalized = PathBuf::new();
    for component in project.root().join(path).components() {
        match component {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            _ => normalized.push(component),
        }
    }
    normalized
}

impl Libraries {
    pub fn read(&self, project: &Project, raw: &str, budget: &Budget) -> Result<Content> {
        budget.check()?;
        if let Some(path) = raw.strip_prefix("jrt:") {
            return self.jrt(project, path, budget);
        }
        let Some((jar, entry)) = raw.split_once("!/") else {
            return Content::load(
                raw,
                project.bytes(project.resolve_uri(raw)?, MAX_FILE_BYTES)?,
            );
        };
        archive::validate(entry)?;
        let path = file_path(
            jar.strip_prefix("jar://")
                .or_else(|| jar.strip_prefix("jar:"))
                .unwrap_or(jar),
        )?;
        let external = absolute(project, &path);
        if java_home().is_some_and(|sdk| external == sdk || external == sdk.join("lib/modules")) {
            return self.jrt(project, entry, budget);
        }
        ensure!(
            matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("jar" | "zip" | "jmod")
            ),
            "Expected a JAR, ZIP or JMOD path"
        );
        if let Ok(relative) = project.relative(&path) {
            let mut archive = archive::open(project, &relative)?;
            return Content::load(entry, archive::read(&mut archive, entry, budget)?);
        }
        let index = self.index(project, budget)?;
        let loc = index
            .archives
            .archive_entry(&external, entry)
            .context("Archive outside project or configured dependencies")?;
        Content::load(entry, index.archives.content(&loc, budget)?)
    }
    fn jrt(&self, project: &Project, raw: &str, budget: &Budget) -> Result<Content> {
        let path = raw.strip_prefix("//").unwrap_or(raw);
        let entry = if let Some((prefix, entry)) = path.split_once("!/") {
            let sdk = java_home().context("No configured Java SDK")?;
            let path = absolute(project, Path::new(prefix));
            ensure!(
                path == sdk || path == sdk.join("lib/modules"),
                "This JRT is not configured"
            );
            entry
        } else {
            path.trim_start_matches('/')
        };
        let entry = entry.strip_prefix("modules/").unwrap_or(entry);
        archive::validate(entry)?;
        let (module, internal) = entry
            .split_once('/')
            .context("JRT path should include a module name")?;
        let index = self.index(project, budget)?;
        let legacy = module == "java.base"
            && java_home().is_some_and(|d| d.join("jre/lib/rt.jar").is_file());
        if let Some(stem) = internal
            .strip_suffix(".class")
            .or_else(|| internal.strip_suffix(".java"))
        {
            let base = stem.split('$').next().unwrap_or(stem).replace('/', ".");
            if let Some(loc) = index.get(&base)
                && matches!(index.archives.roots[loc.root].kind, Kind::SdkSources)
                && (loc.entry.split_once('/').is_some_and(|(m, _)| m == module)
                    || (legacy && loc.entry.ends_with(&format!("{stem}.java"))))
            {
                return Content::load(&loc.entry, index.archives.content(loc, budget)?);
            }
        }
        if legacy
            && let Some(sdk) = java_home()
            && let Some(loc) = index
                .archives
                .archive_entry(&sdk.join("jre/lib/rt.jar"), internal)
        {
            return Content::load(internal, index.archives.content(&loc, budget)?);
        }
        if let Some(root) = index
            .archives
            .roots
            .iter()
            .position(|r| matches!(&r.kind,Kind::Jmod(m) if m==module))
        {
            let loc = Location {
                root,
                entry: format!("classes/{internal}"),
            };
            return Content::load(internal, index.archives.content(&loc, budget)?);
        }
        if let Some(root) = index
            .archives
            .roots
            .iter()
            .position(|r| matches!(r.kind, Kind::Image))
        {
            let loc = Location {
                root,
                entry: entry.to_owned(),
            };
            return Content::load(internal, index.archives.content(&loc, budget)?);
        }
        bail!("Cannot locate Java runtime module {module}")
    }
}
