//! Checks on empty Java SE collections and maps. The call may be nested
//! inside a returned or consumed expression, including another call.
mod access;
mod balance;
mod facts;
mod flow;
mod local;
mod origin;
pub(super) use local::check as local;

use crate::{Collector, Severity, source::unparen, suppression};
use anyhow::Result;
use rivo_java::Resolver;
use rivo_java_se::reference_assignable;
use tree_sitter::Node;

const REDUNDANT: &str = "RedundantCollectionOperation";
const BALANCE: &str = "MismatchedCollectionQueryUpdate";
const EMPTY: &str = "RedundantOperationOnEmptyContainer";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Family {
    Collection,
    Map,
}

impl Family {
    pub(crate) fn platform(owner: &str, release: Option<u16>) -> Option<Self> {
        if reference_assignable(owner, "java.util.Collection", release) == Some(true) {
            Some(Self::Collection)
        } else if reference_assignable(owner, "java.util.Map", release) == Some(true) {
            Some(Self::Map)
        } else {
            None
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Collection => "Collection",
            Self::Map => "Map",
        }
    }

    fn redundant(self, method: &str) -> bool {
        match method {
            "remove" | "clear" | "forEach" | "replaceAll" => true,
            "sort" | "removeAll" | "retainAll" | "removeIf" | "iterator" | "stream"
            | "parallelStream" => self == Self::Collection,
            "get" | "replace" => self == Self::Map,
            _ => false,
        }
    }
}

pub(super) fn enabled(report: &Collector<'_>) -> bool {
    [EMPTY, BALANCE, REDUNDANT, "ConstantValue", "DataFlowIssue"]
        .iter()
        .any(|rule| {
            report
                .profile
                .level(rule, Severity::Warning)
                .is_some_and(|s| s >= report.minimum)
        })
}

pub(super) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    call: Node<'_>,
    text: &str,
) -> Result<()> {
    let Some(receiver) = call.child_by_field_name("object").map(unparen) else {
        return Ok(());
    };
    if receiver.byte_range().len() <= 1024
        && let Some(origin) = origin::resolve(r, file, receiver)
        && origin.seed != origin::Seed::Copied
    {
        let usage = access::Usage::bind(r, file, receiver);
        if usage.call().is_some() || matches!(usage.action, access::Action::Iterate) {
            facts::empty(report, text, origin, usage)?;
        }
    }
    Ok(())
}

fn warn(
    report: &mut Collector<'_>,
    text: &str,
    family: Family,
    receiver: Node<'_>,
    call: Node<'_>,
) -> Result<()> {
    if !suppression::java(call, text, receiver.start_byte(), EMPTY) {
        let label = family.label();
        let object = &text[receiver.byte_range()];
        report.add(
            report.lines.position(receiver.start_byte())?,
            Severity::Warning,
            Some(EMPTY),
            format!("{label} '{object}' is always empty"),
        );
    }
    Ok(())
}
