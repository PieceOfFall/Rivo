//! Convert compiler diagnostics into project-relative, 1-based locations.
use regex::Regex;
use rivo_core::{Project, slash};
use rivo_process::Output;
use serde::Serialize;
use std::{collections::HashSet, sync::LazyLock};

#[derive(Debug, Serialize, Clone, Hash, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    pub kind: String,
    #[serde(skip)]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
}
impl Problem {
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: "ERROR".into(),
            detail: None,
            file: None,
            line: None,
            column: None,
        }
    }
    pub fn parse(project: &Project, out: &Output) -> Vec<Self> {
        static ANSI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;]*m").unwrap());
        static MAVEN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^\[(ERROR|WARNING)\]\s+(.+?):\[(\d+),(\d+)\]\s*(.+)$").unwrap()
        });
        static JAVAC: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(.+?\.(?:java|kt|kts)):(\d+)(?::(\d+))?:\s*(error|warning):\s*(.+)$")
                .unwrap()
        });
        static KT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^([ew]):\s+(?:file://)?(.+?\.(?:kt|java|kts)):(\d+):(\d+)\s*:?\s*(.+)$")
                .unwrap()
        });
        let text = out.text();
        let sanitized = ANSI.replace_all(&text, "");
        let mut problems = Vec::new();
        let mut seen = HashSet::new();
        let lines = sanitized.lines().collect::<Vec<_>>();
        for (i, raw) in lines.iter().enumerate() {
            let line = raw.trim();
            let mut detail = None;
            let (kind, file, row, col, message) =
                if let Some(c) = MAVEN.captures(line).or_else(|| KT.captures(line)) {
                    let severity = match &c[1] {
                        "w" | "WARNING" => "WARNING",
                        _ => "ERROR",
                    };
                    (
                        severity,
                        c[2].to_owned(),
                        c[3].parse().ok(),
                        c[4].parse().ok(),
                        c[5].to_owned(),
                    )
                } else if let Some(c) = JAVAC.captures(line) {
                    let severity = if &c[4] == "error" { "ERROR" } else { "WARNING" };
                    let column = c.get(3).and_then(|m| m.as_str().parse().ok()).or_else(|| {
                        let caret = lines.get(i + 2)?;
                        let (prefix, _) = caret.split_once('^')?;
                        prefix
                            .trim()
                            .is_empty()
                            .then(|| prefix.encode_utf16().count() + 1)
                    });
                    let (message, description) = javac(&lines, i, &c[5]);
                    detail = description;
                    (
                        severity,
                        c[1].to_owned(),
                        c[2].parse().ok(),
                        column,
                        message,
                    )
                } else {
                    continue;
                };
            let file = project.resolve_uri(&file).ok().map(|p| slash(&p));
            let problem = Self {
                kind: kind.into(),
                detail,
                message: message.chars().take(4096).collect(),
                file,
                line: row,
                column: col,
            };
            if seen.insert(problem.clone()) {
                problems.push(problem);
            }
            if problems.len() >= 1000 {
                break;
            }
        }
        if !out.success() && !out.timed_out && !problems.iter().any(|p| p.kind == "ERROR") {
            let reason = lines
                .iter()
                .copied()
                .find(|l| l.starts_with("[ERROR]") || l.starts_with("FAILURE:"))
                .or_else(|| lines.iter().rev().copied().find(|s| !s.trim().is_empty()))
                .unwrap_or("Build failed with no diagnostic output");
            problems.push(Self::error(reason.chars().take(2048).collect::<String>()));
        }
        problems
    }
}

/// Use only javac's indented diagnostic continuation, never the source
/// excerpt or caret that precedes it. Keep the presentation bounded.
fn javac(lines: &[&str], row: usize, first: &str) -> (String, Option<String>) {
    let mut summary = first.to_owned();
    let mut details = String::new();
    if lines.get(row + 2).is_some_and(|line| line.trim() == "^") {
        for line in lines.iter().skip(row + 3).take(64) {
            if !line.starts_with("  ") || first.len() + details.len() + line.len() > 16 * 1024 {
                break;
            }
            if first == "cannot find symbol"
                && summary == first
                && let Some(item) = line.trim().strip_prefix("symbol:")
            {
                summary.push(' ');
                summary.push_str(item.trim());
            }
            details.push('\n');
            details.push_str(line.trim_end());
        }
    }
    let description = (!details.is_empty()).then(|| format!("{first}{details}"));
    (summary, description)
}
