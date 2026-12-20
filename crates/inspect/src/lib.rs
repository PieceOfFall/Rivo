//! Project-aware, read-only diagnostics. Compilers are intentionally invoked
//! only by the trusted build path, never by the live editor checks.
mod annotations;
mod api_usage;
mod calls;
mod console;
mod containers;
mod declarations;
mod duplicates;
mod exceptions;
mod flow;
mod imports;
mod language;
mod nullability;
mod profile;
mod runtime;
mod sdk;
mod source;
mod spring;
mod style;
mod suppression;
mod unused;
mod variables;

pub use flow::verify_java_method;
pub use imports::unnecessary_imports;
pub use profile::Profile;

use anyhow::{Context, Result, bail};
use rivo_core::{Budget, Lines, Position, Project, slash};
use rivo_java::{Index, Snapshot};
use rivo_syntax::Lang;
use roxmltree::{Document, ParsingOptions};
use serde::Serialize;
use std::{collections::HashSet, path::Path, sync::Arc};

#[derive(PartialEq, Eq, PartialOrd, Ord, Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Severity {
    #[serde(rename = "WEAK WARNING")]
    WeakWarning,
    DebuggerSuggestion,
    Warning,
    Error,
}
impl Severity {
    pub fn minimum(name: &str) -> Result<Self> {
        match name {
            "error" => Ok(Self::Error),
            "strong_warning" => Ok(Self::Warning),
            "warning" => Ok(Self::WeakWarning),
            _ => bail!("min_severity must be one of: warning, strong_warning, error"),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub severity: Severity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inspection_id: Option<String>,
    pub description: String,
    pub line_text: String,
    pub line: usize,
    pub column: usize,
    #[serde(skip)]
    through: Position,
    /// A declaration visitor reports its descriptors together, after its
    /// children. Its highlight ranges can start well before those children.
    #[serde(skip)]
    owner_end: Option<Position>,
    /// Distinct PSI declarations may share a modifier and public range.
    #[serde(skip)]
    subject: Option<usize>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileReport {
    pub file_path: String,
    pub problems: Vec<Problem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_analyzed_reason: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub timed_out: bool,
}
#[derive(Default, Serialize)]
pub struct Batch {
    pub items: Vec<FileReport>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
}

pub struct Analyzer<'a> {
    project: &'a Project,
    index: &'a Index,
    profile: Profile,
    classpath: Option<rivo_classpath::CheckClasspath>,
    sdk: Option<u16>,
    libraries: rivo_classpath::Libraries,
    current: Option<Arc<Snapshot>>,
    allow_plain_text: bool,
    idea_compatibility: bool,
}
impl<'a> Analyzer<'a> {
    pub fn new(project: &'a Project, index: &'a Index, budget: &Budget) -> Result<Self> {
        Ok(Self {
            project,
            index,
            profile: Profile::read(project, budget)?,
            current: None,
            allow_plain_text: false,
            idea_compatibility: false,
            classpath: None,
            libraries: Default::default(),
            sdk: rivo_toolchain::jdk::java_home().and_then(|dir| rivo_toolchain::jdk::major(&dir)),
        })
    }
    /// A plain text document can be queried for editor problems, but it
    /// must not count as analyzed in a change validation report.
    pub fn with_plain_text(mut self, allow: bool) -> Self {
        self.allow_plain_text = allow;
        self
    }
    /// Follow the IDEA inspection surface, including its treatment
    /// of plain text documents and nested type-use annotations.
    pub fn with_idea_compatibility(mut self, enabled: bool) -> Self {
        self.idea_compatibility = enabled;
        self.with_plain_text(enabled)
    }
    /// Pin diagnostics to the source revision used for impact analysis.
    pub fn with_snapshot(mut self, snapshot: Arc<Snapshot>) -> Self {
        self.current = Some(snapshot);
        self
    }
    pub fn with_libraries(mut self, libraries: &rivo_classpath::Libraries) -> Self {
        self.libraries = libraries.clone();
        self.classpath = None;
        self
    }
    pub fn batch(&mut self, files: &[String], level: Severity, budget: &Budget) -> Result<Batch> {
        if self.current.is_none() && files.iter().take(1000).any(|p| Lang::for_path(p).is_some()) {
            self.current = Some(
                self.index
                    .snapshot_for(files.iter().take(1000).map(String::as_str), budget)?,
            );
        }
        let mut batch = Batch::default();
        let mut seen = HashSet::new();
        let mut total = 0;
        for input in files {
            let path = slash(&self.project.resolve_uri(input)?);
            if !seen.insert(path.clone()) {
                continue;
            }
            if batch.items.len() >= 1000 || total >= 5000 {
                batch.more = true;
                break;
            }
            let mut item = FileReport {
                file_path: path.clone(),
                ..Default::default()
            };
            match self.check(&path, level, budget) {
                Ok(mut problems) => {
                    if problems.len() + total > 5000 {
                        problems.truncate(5000 - total);
                        batch.more = true;
                    }
                    total += problems.len();
                    item.problems = problems;
                }
                Err(e) if budget.cancel.is_cancelled() => return Err(e),
                Err(_) if budget.remaining().is_zero() => {
                    item.timed_out = true;
                    batch.more = true;
                }
                Err(e) => item.not_analyzed_reason = Some(e.to_string()),
            }
            batch.items.push(item);
            if batch.more {
                break;
            }
        }
        Ok(batch)
    }
    pub fn check(&mut self, path: &str, level: Severity, budget: &Budget) -> Result<Vec<Problem>> {
        budget.check()?;
        let (text, source) = if Lang::for_path(path).is_some() {
            if self.current.is_none() {
                self.current = Some(self.index.snapshot_for([path], budget)?);
            }
            let db = self.current.as_ref().context("Missing source snapshot")?;
            let file = db.file(path)?;
            (
                db.files[file as usize].checked_text(self.project)?,
                Some((db, file)),
            )
        } else {
            (self.project.text(path)?, None)
        };
        let mut report = Collector {
            index: self.index,
            project: self.project,
            problems: vec![],
            suppressions: None,
            lines: Lines::new(&text),
            profile: &self.profile,
            minimum: level,
            enhanced: !self.idea_compatibility,
            budget,
        };
        if let Some((db, file)) = source {
            if self.classpath.is_none() {
                self.classpath = Some(self.libraries.check_classpath(self.project, budget)?);
            }
            let classpath = self
                .classpath
                .as_mut()
                .context("Missing compile classpath")?;
            let project_files = db.files.len();
            let source_db = db;
            let db = classpath.for_file(self.project, db, file, budget)?;
            let level = classpath
                .model()
                .module_for(Path::new(path))
                .and_then(|module| module.java_version_for(Path::new(path)))
                .and_then(rivo_toolchain::jdk::version)
                .or(self.sdk);
            report.source(&db, file, &text, level, project_files, classpath)?;
            report.duplicates(source_db, file, classpath)?;
            if let Some(v @ 8..=24) = level {
                report.platform(&db, file, v, &self.libraries.platform)?;
            }
        } else {
            match Path::new(path).extension().and_then(|v| v.to_str()) {
                Some("json") => {
                    if let Err(e) = serde_json::from_str::<serde_json::Value>(&text) {
                        let line = report.lines.line(e.line()).unwrap_or("");
                        let end =
                            line.floor_char_boundary(e.column().saturating_sub(1).min(line.len()));
                        report.error(
                            e.line().max(1),
                            1 + line[..end].encode_utf16().count(),
                            e.to_string(),
                        );
                    }
                }
                Some("xml" | "iml" | "xsd" | "svg") => {
                    let opts = ParsingOptions {
                        allow_dtd: true,
                        nodes_limit: 250_000,
                        ..Default::default()
                    };
                    if let Err(e) = Document::parse_with_options(&text, opts) {
                        let pos = e.pos();
                        report.error(pos.row as usize, pos.col as usize, e.to_string());
                    }
                }
                // Project::text already rejects binary data, invalid UTF-8,
                // out-of-scope paths and oversized files. Plain text has no
                // additional language grammar or compiler inspections.
                Some("txt" | "log") if self.allow_plain_text => {}
                _ => bail!("Unsupported file type: {path}"),
            }
        }
        report.problems.sort_by_key(|p| {
            let visit = p.owner_end.unwrap_or(p.through);
            (
                p.severity != Severity::Error,
                visit.line,
                std::cmp::Reverse(p.owner_end.map_or(p.line, |_| 0)),
                visit.column,
                p.through.line,
                p.through.column,
                p.column,
                p.severity,
            )
        });
        report.problems.dedup_by(|a, b| {
            a.subject == b.subject
                && a.description == b.description
                && a.line == b.line
                && a.column == b.column
        });
        budget.check()?;
        Ok(report.problems)
    }
}
struct Collector<'a> {
    index: &'a Index,
    project: &'a Project,
    lines: Lines<'a>,
    suppressions: Option<suppression::Scopes>,
    profile: &'a Profile,
    minimum: Severity,
    enhanced: bool,
    problems: Vec<Problem>,
    budget: &'a Budget,
}
impl Collector<'_> {
    fn error(&mut self, line: usize, column: usize, message: impl Into<String>) {
        self.add(
            Position { line, column },
            Severity::Error,
            None,
            message.into(),
        );
    }
    fn add(&mut self, at: Position, default: Severity, id: Option<&str>, description: String) {
        self.add_through(at, at, default, id, description);
    }

    /// Whole-declaration diagnostics sort by the extent of the evidence
    /// while their public location stays on the declared identifier.
    fn add_through(
        &mut self,
        at: Position,
        through: Position,
        default: Severity,
        id: Option<&str>,
        description: String,
    ) {
        self.add_from(at, through, default, id, description, None);
    }

    fn add_from(
        &mut self,
        at: Position,
        through: Position,
        default: Severity,
        id: Option<&str>,
        description: String,
        subject: Option<usize>,
    ) {
        if self.problems.len() >= 1000 {
            return;
        }
        let severity = if let Some(id) = id {
            let Some(level) = self.profile.level(id, default) else {
                return;
            };
            let suppressed = if let Some(scopes) = &self.suppressions {
                scopes.covers(&self.lines, at, id)
            } else {
                self.lines
                    .line(at.line.saturating_sub(1))
                    .unwrap_or("")
                    .trim()
                    .strip_prefix("//noinspection")
                    .is_some_and(|s| suppression::contains(s, id))
            };
            if suppressed {
                return;
            }
            level
        } else {
            default
        };
        if severity < self.minimum {
            return;
        }
        let line_text = self
            .lines
            .line(at.line)
            .unwrap_or("")
            .chars()
            .take(2048)
            .collect();
        self.problems.push(Problem {
            severity,
            inspection_id: id.map(str::to_owned),
            description,
            line_text,
            line: at.line,
            column: at.column,
            through,
            owner_end: None,
            subject,
        });
    }
}
