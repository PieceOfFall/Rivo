//! Java inspection IDs can have aliases that differ from the configured rule.
mod annotations;
mod statements;

use crate::Collector;
use rivo_classpath::CheckClasspath;
use rivo_syntax::{Kind, javadoc};
use std::sync::Arc;
use tree_sitter::Tree;

type Ranges = Vec<(std::ops::Range<usize>, Arc<str>)>;

/// LocalInspectionTool.getID and getAlternativeID are independent of
/// the short name used by the profile and returned in lint_files.
fn ids(short_name: &str) -> (&str, Option<&'static str>) {
    match short_name {
        "RawUseOfParameterizedType" => ("rawtypes", Some("RawUseOfParameterized")),
        "ClassEscapesItsScope" => ("ClassEscapesDefinedScope", None),
        "IgnoreResultOfCall" => ("ResultOfMethodCallIgnored", None),
        "EmptyStatementBody" => ("StatementWithEmptyBody", None),
        "Deprecation" => ("deprecation", None),
        "UnnecessaryReturn" => ("UnnecessaryReturnStatement", None),
        "UNCHECKED_WARNING" | "SafeVarargsDetector" => ("unchecked", None),
        "UnusedDeclaration" => ("unused", None),
        other => (other, None),
    }
}

pub(super) fn matches(part: &str, id: &str) -> bool {
    let (primary, alternative) = ids(id);
    part == primary
        || Some(part) == alternative
        || part.eq_ignore_ascii_case("all")
        || (part == "ConstantConditions" && matches!(id, "DataFlowIssue" | "ConstantValue"))
        || (part == "unused" && matches!(id, "UnusedReturnValue" | "FieldCanBeLocal"))
}

impl Collector<'_> {
    /// Early gate for checks that can avoid work, or that have a Java
    /// alias. The final diagnostic filter uses this same set of scopes.
    pub(super) fn suppressed(&self, byte: usize, id: &str) -> bool {
        self.suppressions
            .as_ref()
            .is_some_and(|scopes| scopes.covers_byte(byte, id))
    }
}

/// JavaSuppressionUtil consults the *nearest* statement, then the variable
/// and its documented owners. Only declaration scopes extend into a nested
/// statement. Resolve their constant values once per file.
#[derive(Default)]
pub(super) struct Scopes {
    declarations: Ranges,
    statements: Option<statements::Statements>,
}

impl Scopes {
    pub(super) fn collect(
        tree: &Tree,
        text: &str,
        resolver: &mut rivo_java::Resolver<'_>,
        file: u32,
        classpath: &CheckClasspath,
        report: &Collector<'_>,
    ) -> anyhow::Result<Self> {
        let mut declarations = Ranges::new();
        let db = resolver.db;
        let unit = db.unit(file);
        let statements = statements::collect(tree, unit, text, report.budget)?;
        if text.contains("@noinspection") {
            let release = db.release(file);
            let mut last = None;
            for (index, symbol) in unit.symbols.iter().enumerate() {
                if index.is_multiple_of(128) {
                    report.budget.check()?;
                }
                let mut range = symbol.extent.start as usize..symbol.extent.end as usize;
                if symbol.kind == Kind::Local || last == Some(range.start) {
                    continue;
                }
                last = Some(range.start);
                let Some(doc) = javadoc::attached_range(unit, text, range.start, release) else {
                    continue;
                };
                if !text[doc.clone()].contains("@noinspection") {
                    continue;
                }
                let Some(body) = javadoc::attached(unit, text, range.start, release) else {
                    continue;
                };
                // PsiDocComment.findTagByName consults only the first block
                // tag. An example in a code or literal tag is not a directive.
                if let Some(tag) = javadoc::block_tags(&body).find(|t| t.name == "noinspection") {
                    range.start = doc.start;
                    declarations.push((range, Arc::from(tag.value().1)));
                }
            }
        }
        annotations::collect(&mut declarations, tree, text, resolver, file, classpath, report)?;
        declarations.sort_unstable_by_key(|(range, _)| range.start);
        Ok(Self {
            declarations,
            statements,
        })
    }

    pub(super) fn covers(
        &self,
        lines: &rivo_core::Lines<'_>,
        pos: rivo_core::Position,
        id: &str,
    ) -> bool {
        if self.declarations.is_empty() && self.statements.is_none() {
            return false;
        }
        lines.offset(pos).is_ok_and(|byte| self.covers_byte(byte, id))
    }

    fn covers_byte(&self, byte: usize, id: &str) -> bool {
        self.statements.as_ref().is_some_and(|s| s.covers(byte, id))
            || self
                .declarations
                .iter()
                .take_while(|(range, _)| range.start <= byte)
                .any(|(range, list)| range.contains(&byte) && java_ids(list, id))
    }
}

pub(super) fn contains(list: &str, id: &str) -> bool {
    list.split([',', ' ', '\t']).any(|part| matches(part, id))
}

fn java_ids(list: &str, id: &str) -> bool {
    // StringUtil.tokenize uses StringTokenizer delimiters, not a regex.
    list.split(['[', ',', ' ', ']'])
        .any(|part| matches(part.trim_matches(|c| c <= ' '), id))
}
