//! Syntax and binding checks piggyback on the existing Java tree walk.
mod casts;
mod conditions;
mod control;
mod declarations;
mod jumps;
mod monitors;
mod sizes;
mod strings;

use crate::{Collector, Severity, flow::children, suppression};
use anyhow::Result;
use rivo_java::Resolver;
use tree_sitter::Node;

const DUPLICATE: &str = "DuplicateCondition";
const FEW: &str = "SwitchStatementWithTooFewBranches";
const EMPTY: &str = "EmptyStatementBody";
const DEFAULT: &str = "DefaultNotLastCaseInSwitch";
const ARRAY: &str = "CStyleArrayDeclaration";
const MONITOR: &str = "SynchronizationOnLocalVariableOrMethodParameter";
const CHARACTERS: &str = "NonAsciiCharacters";

pub(super) struct Checks {
    casts: bool,
    sizes: bool,
    strings: bool,
    jumps: bool,
    semicolon: bool,
    sync_body: bool,
    conditions: bool,
    switch: bool,
    empty: bool,
    monitors: bool,
    arrays: bool,
    characters: bool,
}

impl Checks {
    pub(super) fn new(report: &Collector<'_>, text: &str) -> Option<Self> {
        if report.minimum == Severity::Error && !report.profile.promotes_warnings() {
            return None;
        }
        let enabled = |id| {
            report
                .profile
                .level(id, Severity::Warning)
                .is_some_and(|severity| severity >= report.minimum)
        };
        Some(Self {
            casts: enabled(casts::RULE),
            strings: strings::RULES.into_iter().any(enabled),
            sizes: [sizes::RULE, sizes::EQUALITY, "ConstantValue"]
                .into_iter()
                .any(enabled),
            jumps: jumps::RULES.into_iter().any(enabled),
            semicolon: enabled("UnnecessarySemicolon"),
            sync_body: enabled("EmptySynchronizedStatement"),
            conditions: enabled(DUPLICATE) || enabled("ConstantValue"),
            switch: [FEW, EMPTY, DEFAULT].into_iter().any(enabled),
            empty: enabled(EMPTY),
            monitors: enabled(MONITOR),
            arrays: enabled(ARRAY),
            characters: (enabled(CHARACTERS) && !text.is_ascii())
                || (enabled("UnnecessaryUnicodeEscape") && text.contains("\\u")),
        })
    }

    pub(super) fn visit(
        &self,
        report: &mut Collector<'_>,
        resolver: &mut Resolver<'_>,
        file: u32,
        node: Node<'_>,
        kind: &str,
        text: &str,
    ) -> Result<()> {
        if report.problems.len() >= 1000 {
            return Ok(());
        }
        if self.conditions && kind == "if_statement" {
            conditions::check(report, resolver, file, node, text)?;
        }
        match kind {
            "binary_expression" => {
                if self.sizes {
                    sizes::check(report, resolver, file, node, text)?;
                }
                if self.strings {
                    strings::comparison(report, resolver, file, node, text)?;
                }
                Ok(())
            }
            "object_creation_expression" if self.strings => {
                strings::constructor(report, resolver, file, node, text)
            }
            "method_invocation" if self.strings => {
                strings::method(report, resolver, file, node, text)
            }
            "block" | "constructor_body" | "switch_block_statement_group" if self.semicolon => {
                let punctuation = if kind == "switch_block_statement_group" {
                    1
                } else {
                    2
                };
                if node.child_count() > node.named_child_count() + punctuation {
                    control::extra_semicolons(report, node, text)?;
                }
                Ok(())
            }
            "continue_statement" | "break_statement" if self.jumps => {
                jumps::check(report, node, text)
            }
            "switch_expression" if self.switch => control::switch(report, node, text),
            "if_statement"
            | "while_statement"
            | "do_statement"
            | "for_statement"
            | "enhanced_for_statement"
                if self.empty =>
            {
                control::empty_body(report, node, text)
            }
            "dimensions" if self.arrays => declarations::array(report, node, text),
            "synchronized_statement" if self.monitors || self.sync_body => {
                if self.sync_body
                    && let Some(body) = node.child_by_field_name("body")
                    && children(body).next().is_none()
                {
                    warn(
                        report,
                        node,
                        text,
                        node.start_byte(),
                        "EmptySynchronizedStatement",
                        "Empty 'synchronized' statement".into(),
                    )?;
                }
                if !self.monitors {
                    return Ok(());
                }
                monitors::check(report, resolver, file, node, text)
            }
            "identifier" | "type_identifier" if self.characters => {
                declarations::identifier(report, node, text)
            }
            _ => Ok(()),
        }
    }
}

fn unparen(mut value: Node<'_>) -> Node<'_> {
    while value.kind() == "parenthesized_expression" {
        let Some(inner) = children(value).next() else {
            break;
        };
        value = inner;
    }
    value
}

fn warn(
    report: &mut Collector<'_>,
    node: Node<'_>,
    text: &str,
    offset: usize,
    rule: &str,
    description: String,
) -> Result<()> {
    if !suppression::java(node, text, offset, rule) {
        let position = report.lines.position(offset)?;
        let level = if rule == sizes::EQUALITY {
            Severity::WeakWarning
        } else {
            Severity::Warning
        };
        report.add(position, level, Some(rule), description);
    }
    Ok(())
}
