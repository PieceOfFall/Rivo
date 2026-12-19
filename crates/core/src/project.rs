use anyhow::{Context, Result, bail, ensure};
use cap_std::{ambient_authority, fs::Dir};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

pub fn slash(path: &Path) -> String {
    path.to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/")
}

/// Metadata hint for immutable local repository artifacts. Project source
/// and descriptor identity use content digests independently of this stamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    length: u64,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl FileStamp {
    pub fn cache_key(&self) -> Option<String> {
        self.modified.map(|_| format!("{self:?}"))
    }
}

#[derive(Clone, Debug)]
pub struct Project {
    root: Arc<Path>,
    aliases: Arc<[PathBuf]>,
    case_sensitive: bool,
    pub(crate) dir: Arc<Dir>,
}

impl Project {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let input = path.as_ref();
        let root = crate::canonical_path(input)
            .with_context(|| format!("Cannot open project {}", input.display()))?;
        ensure!(root.is_dir(), "Project root must be a directory");
        let dir = Dir::open_ambient_dir(&root, ambient_authority())?;
        let mut aliases = Vec::new();
        if let Some(lexical) = crate::platform::lexical_absolute(input)
            && lexical != root
        {
            aliases.push(lexical);
        }
        let case_sensitive = crate::platform::is_case_sensitive(&root);
        Ok(Self {
            root: root.into(),
            aliases: aliases.into(),
            case_sensitive,
            dir: Arc::new(dir),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    /// Combine project-relative components before every filesystem operation.
    /// cap-std additionally prevents escaping the root via a changed directory link.
    pub fn relative(&self, path: impl AsRef<Path>) -> Result<PathBuf> {
        let path = path.as_ref();
        let path = if path.is_absolute() {
            crate::platform::strip_prefix_os(path, self.root())
                .or_else(|| {
                    self.aliases
                        .iter()
                        .find_map(|alias| crate::platform::strip_prefix_os(path, alias))
                })
                .or_else(|| crate::platform::strip_canonical_root(path, self.root()))
                .context("Path is outside the project")?
        } else {
            path
        };
        let mut out = PathBuf::new();
        for component in path.components() {
            match component {
                Component::Normal(name) => {
                    let name = name.to_str().context("Non-UTF-8 path")?;
                    ensure!(
                        !name.eq_ignore_ascii_case(".git") && !name.eq_ignore_ascii_case(".rivo"),
                        "Access to project metadata is restricted"
                    );
                    ensure!(!name.contains('\0'), "Invalid path");
                    #[cfg(windows)]
                    ensure!(
                        !name.contains(':') && !name.ends_with([' ', '.']),
                        "Invalid Windows path"
                    );
                    out.push(name);
                }
                Component::CurDir => {}
                Component::ParentDir if out.pop() => {}
                _ => bail!("Path is outside the project"),
            }
        }
        if out.as_os_str().is_empty() {
            out.push(".");
        }
        Ok(out)
    }

    /// Restrict subsequent file access to a directory beneath this project.
    pub fn subproject(&self, path: &str) -> Result<Self> {
        let relative = self.resolve_uri(path)?;
        let canonical = self.dir.canonicalize(&relative)?;
        let checked = self.relative(canonical)?;
        let dir = self.dir.open_dir(&checked)?;
        let root = if checked == Path::new(".") {
            self.root().to_owned()
        } else {
            self.root().join(&checked)
        };
        let aliases: Vec<PathBuf> = self
            .aliases
            .iter()
            .map(|alias| {
                if checked == Path::new(".") {
                    alias.clone()
                } else {
                    alias.join(&checked)
                }
            })
            .collect();
        Ok(Self {
            root: root.into(),
            aliases: aliases.into(),
            case_sensitive: self.case_sensitive,
            dir: Arc::new(dir),
        })
    }
    pub fn resolve_uri(&self, path: &str) -> Result<PathBuf> {
        if path.starts_with("file:") {
            let path = url::Url::parse(path)?
                .to_file_path()
                .map_err(|_| anyhow::anyhow!("Invalid file URL"))?;
            self.relative(path)
        } else {
            self.relative(path)
        }
    }

    /// Check a named project file without reading its contents. Callers still
    /// open through the capability and validate file kind and size on access.
    pub fn require_file(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = self.relative(path)?;
        match self.dir.symlink_metadata(&path) {
            Ok(meta) => ensure!(meta.is_file(), "Not a file: {}", path.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                bail!("File not found: {}", path.display())
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    /// Probe a regular file without opening its content. A later read still
    /// goes through the same directory capability and rechecks size and type.
    pub fn stamp(&self, path: impl AsRef<Path>, limit: u64) -> Result<FileStamp> {
        #[cfg(unix)]
        use cap_std::fs::MetadataExt;
        let metadata = self.dir.symlink_metadata(self.relative(path)?)?;
        ensure!(
            metadata.is_file() && metadata.len() <= limit,
            "Expected a regular file within the size limit"
        );
        Ok(FileStamp {
            length: metadata.len(),
            modified: metadata.modified().ok().map(|t| t.into_std()),
            #[cfg(unix)]
            identity: (
                metadata.dev(),
                metadata.ino(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            ),
        })
    }

    pub fn content_hash(&self, path: impl AsRef<Path>, limit: u64) -> Result<[u8; 32]> {
        Ok(*blake3::hash(&self.bytes(path, limit)?).as_bytes())
    }

    /// Open a size-limited regular project file for random access (e.g. the
    /// central directory of a JAR). The caller limits the expanded bytes.
    pub fn open_regular(&self, path: impl AsRef<Path>, limit: u64) -> Result<std::fs::File> {
        let path = self.relative(path)?;
        let metadata = self.dir.symlink_metadata(&path)?;
        ensure!(metadata.is_file(), "Expected a regular file");
        let file = self.dir.open(&path)?.into_std();
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file() && metadata.len() <= limit,
            "Expected a regular file no larger than {limit} bytes"
        );
        Ok(file)
    }

    pub fn bytes(&self, path: impl AsRef<Path>, limit: u64) -> Result<Vec<u8>> {
        let path = self.relative(path)?;
        let meta = self
            .dir
            .symlink_metadata(&path)
            .with_context(|| format!("File not found: {}", path.display()))?;
        ensure!(!meta.is_dir(), "File {} is a directory", path.display());
        ensure!(
            meta.is_file(),
            "Expected a regular file: {}",
            path.display()
        );
        ensure!(
            meta.len() <= limit,
            "File exceeds {limit} bytes: {}",
            path.display()
        );
        let mut data = Vec::with_capacity(meta.len() as usize);
        self.dir
            .open(&path)?
            .take(limit.saturating_add(1))
            .read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= limit, "File exceeds {limit} bytes");
        Ok(data)
    }

    pub fn text(&self, path: impl AsRef<Path>) -> Result<String> {
        let path = path.as_ref();
        let bytes = self.bytes(path, MAX_FILE_BYTES)?;
        // Known JVM source file types (matching IDEA's JavaFileType/KotlinFileType
        // `isBinary() == false`) may legally contain U+0000 inside string literals
        // or comments (e.g. fuzz-regression tests) and must not be rejected as binary.
        let is_source = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                ext.eq_ignore_ascii_case("java")
                    || ext.eq_ignore_ascii_case("kt")
                    || ext.eq_ignore_ascii_case("kts")
            });
        ensure!(is_source || !bytes.contains(&0), "Binary file");
        String::from_utf8(bytes).context("File is not UTF-8")
    }
}

impl Project {
    /// List only direct regular files in a metadata directory. Missing optional
    /// directories are normal. Symlinks are never followed to collect entries.
    pub fn direct_files(
        &self,
        path: impl AsRef<Path>,
        budget: &crate::Budget,
    ) -> Result<Vec<PathBuf>> {
        self.direct_entries(path, budget, false)
    }
    pub fn direct_dirs(
        &self,
        path: impl AsRef<Path>,
        budget: &crate::Budget,
    ) -> Result<Vec<PathBuf>> {
        self.direct_entries(path, budget, true)
    }
    fn direct_entries(
        &self,
        path: impl AsRef<Path>,
        budget: &crate::Budget,
        dirs: bool,
    ) -> Result<Vec<PathBuf>> {
        let path = self.relative(path)?;
        let entries = match self.dir.read_dir(&path) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.into()),
        };
        let mut files = vec![];
        for entry in entries {
            budget.check()?;
            let entry = entry?;
            let ty = entry.file_type()?;
            if (dirs && ty.is_dir()) || (!dirs && ty.is_file()) {
                files.push(self.relative(path.join(entry.file_name()))?);
            }
            ensure!(files.len() <= 65_536, "Too many directory entries");
        }
        files.sort();
        Ok(files)
    }
}
