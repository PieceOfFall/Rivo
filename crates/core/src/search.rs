use crate::{Budget, Lines, Project, normalized, slash};
use anyhow::{Context, Result, bail, ensure};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;
mod files;
pub use files::java_name_bucket;
mod java_regex;
mod pattern;
pub use pattern::InvalidPattern;
use pattern::Pattern;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Deserialize, Debug)]
pub struct Search {
    pub q: String,
    #[serde(default)]
    pub paths: Option<Vec<String>>,
    #[serde(default, rename = "includeExcluded")]
    pub include_excluded: bool,
    #[serde(default)]
    pub include_external: bool,
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// Selected by the adapter, never by untrusted tool arguments.
    #[serde(skip)]
    pub idea_compat: bool,
}
fn default_limit() -> usize {
    1000
}

impl Search {
    pub fn cap(&self) -> Result<usize> {
        ensure!(!self.q.trim().is_empty(), "Search query is empty");
        ensure!(self.limit > 0, "limit must be > 0");
        Ok(self.limit.min(5000))
    }
    /// Resolve path filters once so file, text, source and classpath searches
    /// agree. In strict mode a basename glob precedes directory expansion.
    pub fn resolve_paths(&mut self, project: &Project) -> Result<()> {
        let Some(paths) = self.paths.as_mut() else {
            return Ok(());
        };
        ensure!(paths.len() <= 512, "Too many path filters");
        for path in paths.iter_mut() {
            let raw = path.trim();
            let (prefix, query) = raw.strip_prefix('!').map_or(("", raw), |q| ("!", q));
            let query = if self.idea_compat {
                query.trim()
            } else {
                query
            };
            if query.is_empty() {
                ensure!(
                    prefix.is_empty() || !self.idea_compat,
                    "Exclude pattern is empty"
                );
                continue;
            }
            let rel = project.relative(query).map_err(|_|{
                anyhow::anyhow!("Specified path '{query}' points to the location outside of the project directory")
            })?;
            let mut pattern = slash(&rel);
            if query.ends_with('/') {
                pattern.push('/');
            } else if (!self.idea_compat || query.trim_start_matches("./").contains('/'))
                && !pattern.contains(['*', '?', '[', '{'])
                && project
                    .dir
                    .symlink_metadata(&rel)
                    .is_ok_and(|meta| meta.is_dir())
            {
                if rel == Path::new(".") {
                    // Root literals only select files directly in the project.
                    pattern = String::from("./*");
                } else {
                    pattern.push_str(if self.idea_compat { "/**" } else { "/*" });
                }
            }
            *path = format!("{prefix}{pattern}");
        }
        Ok(())
    }
    pub fn scope(&self) -> Result<Scope> {
        Scope::new(self.paths.as_deref().unwrap_or_default())
    }
}

pub struct Scope {
    include: GlobSet,
    exclude: GlobSet,
}
fn glob(query: &str) -> Result<globset::Glob> {
    if query == "./*" || query == "./" {
        return Ok(GlobBuilder::new("*").literal_separator(true).build()?);
    }
    let query = query.trim_start_matches("./").trim_start_matches('/');
    let pattern = if query.ends_with('/') {
        format!("{query}**")
    } else if !query.contains('/') {
        format!("**/{query}")
    } else {
        query.into()
    };
    GlobBuilder::new(&pattern)
        .literal_separator(true)
        .backslash_escape(true)
        .build()
        .with_context(|| format!("Invalid glob pattern: {pattern}"))
}
impl Scope {
    pub fn new(paths: &[String]) -> Result<Self> {
        ensure!(paths.len() <= 512, "Too many path filters");
        let mut include = GlobSetBuilder::new();
        let mut exclude = GlobSetBuilder::new();
        for path in paths.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
            if let Some(n) = path.strip_prefix('!') {
                exclude.add(glob(n)?);
            } else {
                include.add(glob(path)?);
            }
        }
        Ok(Self {
            include: include.build()?,
            exclude: exclude.build()?,
        })
    }
    pub fn unrestricted(&self) -> bool {
        self.include.is_empty() && self.exclude.is_empty()
    }
    pub fn matches_archive(&self, path: &str, entry: &str) -> bool {
        (self.include.is_empty() || self.include.is_match(path) || self.include.is_match(entry))
            && !self.exclude.is_match(path)
            && !self.exclude.is_match(entry)
    }
    pub fn matches(&self, path: &str) -> bool {
        (self.include.is_empty() || self.include.is_match(path)) && !self.exclude.is_match(path)
    }
}

pub fn search_result(mut items: Vec<Value>, limit: usize, reason: Option<&str>) -> Value {
    let more = items.len() > limit;
    items.truncate(limit);
    let mut result = json!({"items":items});
    if more {
        result["more"] = true.into();
    }
    if let Some(message) = reason {
        result["partialResultReason"] = message.into();
    }
    result
}

pub fn excluded_dir(name: &str) -> bool {
    matches!(
        name,
        "node_modules"
            | ".gradle"
            | ".cache"
            | ".venv"
            | "__pycache__"
            | "target"
            | "out"
            | "build"
            | "dist"
            | ".idea"
            | ".hg"
            | ".svn"
    )
}

impl Project {
    pub fn walk(&self, include_excluded: bool) -> ignore::Walk {
        self.walk_filtered(include_excluded, !include_excluded)
    }

    /// Build tools also read untracked local conventions. Skip generated
    /// directory trees but include inputs hidden by ignore files.
    pub fn walk_build_inputs(&self) -> ignore::Walk {
        self.walk_filtered(false, false)
    }

    fn walk_filtered(&self, include_excluded: bool, use_ignores: bool) -> ignore::Walk {
        self.walk_builder(include_excluded, use_ignores)
            .sort_by_file_path(|a, b| a.cmp(b))
            .build()
    }

    fn walk_builder(&self, include_excluded: bool, use_ignores: bool) -> WalkBuilder {
        let mut walk = WalkBuilder::new(self.root());
        walk.standard_filters(use_ignores)
            .hidden(false)
            .parents(false)
            .git_global(false)
            .require_git(false)
            .follow_links(false)
            .filter_entry(move |e| {
                if e.depth() == 0 {
                    return true;
                }
                let Some(name) = e.file_name().to_str() else {
                    return false;
                };
                if name.eq_ignore_ascii_case(".git") || name.eq_ignore_ascii_case(".rivo") {
                    return false;
                }
                if e.file_type().is_some_and(|t| t.is_symlink()) {
                    return false;
                }
                if include_excluded || !e.file_type().is_some_and(|t| t.is_dir()) {
                    return true;
                }
                !excluded_dir(name)
                    || e.path()
                        .ancestors()
                        .skip(1)
                        .take(e.depth() - 1)
                        .any(|p| p.ends_with("src"))
            });
        walk
    }

    pub fn files(&self, include_excluded: bool, budget: &Budget) -> Result<Vec<PathBuf>> {
        let mut files = vec![];
        for entry in self.walk(include_excluded) {
            budget.check()?;
            let entry = entry?;
            if entry.file_type().is_some_and(|t| t.is_file()) {
                files.push(entry.path().strip_prefix(self.root())?.to_path_buf());
            }
        }
        Ok(files)
    }

    pub fn search(&self, mode: &str, request: &Search, budget: &Budget) -> Result<Value> {
        let limit = request.cap()?;
        let scope = request.scope()?;
        if mode == "file" && request.idea_compat {
            return self.strict_files(request, &scope, limit, budget);
        }
        let mut items = Vec::new();
        let file_glob = if mode == "file" {
            Some(glob(&request.q)?.compile_matcher())
        } else {
            None
        };
        let pattern = match mode {
            "file" => None,
            "text" => Some(regex::escape(&request.q)),
            "regex" => Some(request.q.clone()),
            _ => bail!("Unknown search mode: {mode}"),
        };
        let java =
            (mode == "regex" && request.idea_compat).then(|| java_regex::translate(&request.q));
        let expression = java
            .as_ref()
            .map(|pattern| pattern.expression.as_ref())
            .or(pattern.as_deref());
        let re = expression.map(Pattern::compile).transpose()?;
        let mut incomplete = None;
        'files: for entry in self.walk(mode == "file" && request.include_excluded) {
            ensure!(!budget.cancel.is_cancelled(), "Request cancelled");
            if budget.remaining().is_zero() {
                incomplete = Some("The search timed out. Narrow the query or pass paths.");
                break;
            }
            let entry = match entry {
                Ok(e) => e,
                Err(_) => {
                    incomplete = Some("Some paths could not be read");
                    continue;
                }
            };
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            let rel = entry.path().strip_prefix(self.root())?;
            let path = slash(rel);
            if !scope.matches(&path) {
                continue;
            }
            if let Some(m) = &file_glob {
                if m.is_match(&path) {
                    items.push(json!({"filePath":path}));
                }
            } else if let Some(m) = &re {
                let text = match self.text(rel) {
                    Ok(s) => s,
                    Err(e) => {
                        if !matches!(e.to_string().as_str(), "Binary file" | "File is not UTF-8") {
                            incomplete = Some("Some files were too large or unreadable");
                        }
                        continue;
                    }
                };
                let text = normalized(&text);
                let mut hits = m.ranges(&text).peekable();
                if hits.peek().is_none() {
                    continue;
                }
                let lines = Lines::new(&text);
                for hit in hits {
                    budget.check()?;
                    let hit = hit?;
                    // IDEA omits the synthetic blank line after a final newline
                    // for line anchors. Absolute \z remains a valid EOF target.
                    if hit.start == text.len()
                        && text.ends_with('\n')
                        && java.as_ref().is_some_and(|expr| expr.line_anchor)
                    {
                        continue;
                    }
                    let start = lines.position(hit.start)?;
                    let end = lines.position(hit.end)?;
                    items.push(json!({"filePath":path,"startLine":start.line,"startColumn":start.column,"endLine":end.line,"endColumn":end.column}));
                    if items.len() > limit {
                        break 'files;
                    }
                }
            }
            if items.len() > limit {
                break;
            }
        }
        Ok(search_result(items, limit, incomplete))
    }

    pub fn tree(&self, directory: &str, max_depth: usize, budget: &Budget) -> Result<Value> {
        ensure!(max_depth <= 128, "maxDepth exceeds 128");
        let path = self.relative(directory)?;
        let full_path = self.root().join(&path);
        let metadata = match self.dir.metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                bail!("No such directory: {}", full_path.display())
            }
            result => result?,
        };
        ensure!(
            metadata.is_dir(),
            "Not a directory: {}",
            full_path.display()
        );
        let mut tree = Tree {
            project: self,
            output: String::new(),
            errors: vec![],
            budget,
            stopped: false,
        };
        tree.visit(&path, max_depth, "", true)?;
        let mut result =
            json!({"traversedDirectory":directory,"tree":tree.output,"errors":tree.errors});
        if tree.stopped {
            result["listingTimedOut"] = true.into();
        }
        Ok(result)
    }
}

struct Tree<'a> {
    project: &'a Project,
    output: String,
    errors: Vec<String>,
    budget: &'a Budget,
    stopped: bool,
}
impl Tree<'_> {
    fn visit(&mut self, path: &Path, depth: usize, indent: &str, last: bool) -> Result<()> {
        if depth == 0 || self.stopped {
            return Ok(());
        }
        ensure!(!self.budget.cancel.is_cancelled(), "Request cancelled");
        if self.budget.remaining().is_zero() {
            self.stopped = true;
            return Ok(());
        }
        ensure!(
            self.output.len() < 4 * 1024 * 1024,
            "Directory listing too large, reduce maxDepth"
        );
        let dir = &self.project.dir;
        let is_dir = dir.symlink_metadata(path)?.is_dir();
        self.output.push_str(indent);
        if indent.is_empty() {
            self.output.push_str(&slash(self.project.root()));
            if path != Path::new(".") {
                self.output.push('/');
                self.output.push_str(&slash(path));
            }
        } else {
            self.output.push_str(if last { "└── " } else { "├── " });
            self.output
                .push_str(&path.file_name().unwrap_or_default().to_string_lossy());
        }
        if is_dir {
            self.output.push('/');
        }
        self.output.push('\n');
        if is_dir && depth > 1 {
            let next = format!("{indent}{}", if last { "    " } else { "│   " });
            let mut names = Vec::new();
            for e in dir.read_dir(path)? {
                let name = e?.file_name();
                if name != ".git" && name != ".rivo" {
                    names.push(name);
                }
                ensure!(names.len() < 100_000, "Directory too large");
                if self.budget.remaining().is_zero() {
                    self.stopped = true;
                    return Ok(());
                }
            }
            names.sort_by_cached_key(|n| n.to_ascii_lowercase());
            for (i, name) in names.iter().enumerate() {
                if self.stopped {
                    break;
                }
                let target = path.join(name);
                match self.visit(&target, depth - 1, &next, i + 1 == names.len()) {
                    Err(e) if e.is::<std::io::Error>() => self
                        .errors
                        .push(format!("Failed to read {}: {e}", target.display())),
                    r => r?,
                }
            }
        }
        Ok(())
    }
}
