use super::source::{self, Location};
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::Snapshot;
use rivo_process::Output;
use rivo_toolchain::Problem;
use serde_json::{Value, json};

/// Map known diagnostic families without repeating source snippets, absolute
/// paths or strings concatenated into compiler messages.
pub fn category(raw: &str) -> &'static str {
    let text = raw.to_lowercase();
    for (kind, patterns) in [
        (
            "unresolvedSymbol",
            &[
                "cannot find symbol",
                "unresolved reference",
                "cannot resolve",
                "找不到符号",
            ][..],
        ),
        (
            "missingPackage",
            &["does not exist", "cannot access", "程序包不存在"],
        ),
        (
            "incompatibleTypes",
            &[
                "incompatible types",
                "type mismatch",
                "cannot be converted",
                "不兼容的类型",
            ],
        ),
        (
            "overload",
            &[
                "cannot be applied",
                "no suitable method",
                "ambiguous",
                "none of the following candidates",
            ],
        ),
        (
            "jdkVersion",
            &[
                "invalid target release",
                "invalid source release",
                "release version",
                "unsupported class file",
                "source option",
                "not supported in -source",
                "invalid flag: --release",
            ],
        ),
        (
            "visibility",
            &["private access", "not public", "protected access"],
        ),
        (
            "missingReturn",
            &["missing return", "a 'return' expression required"],
        ),
        (
            "syntax",
            &[
                "expected",
                "illegal start",
                "unclosed",
                "end of file",
                "expecting",
                "需要",
            ],
        ),
    ] {
        if patterns.iter().any(|s| text.contains(s)) {
            return kind;
        }
    }
    "compiler"
}
pub(super) fn analyze(
    p: &Project,
    db: &Snapshot,
    text: &str,
    limit: usize,
    budget: &Budget,
) -> Result<Option<Value>> {
    // Do not turn a generic process exit line into a compiler diagnostic.
    let output = Output {
        stdout: text.as_bytes().to_vec(),
        code: Some(0),
        ..Default::default()
    };
    let problems = Problem::parse(p, &output);
    if !problems.iter().any(|p| p.kind == "ERROR") {
        return Ok(None);
    }
    let mut primary: Option<Location> = None;
    let mut diagnostics = Vec::new();
    for problem in &problems {
        budget.check()?;
        let location = problem
            .file
            .as_deref()
            .and_then(|path| source::compiler(db, path, problem.line?, problem.column));
        if primary.is_none() && problem.kind == "ERROR" {
            primary = location.clone();
        }
        if diagnostics.len() < limit {
            diagnostics.push(json!({"location":location,"kind":problem.kind,"category":category(&problem.message)}));
        }
    }
    Ok(Some(
        json!({"kind":"compiler","primary":primary,"diagnostics":diagnostics,
        "truncated":problems.len()>limit || problems.len()==1000}),
    ))
}
