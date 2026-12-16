//! Compare accesses across the whole local lifetime. A discarded query
//! doesn't observe the contents, even when the method normally returns data.
use super::{
    BALANCE, Family,
    access::{Action, Usage},
    origin::{Origin, Seed},
};
use crate::{Collector, Severity, suppression};
use anyhow::Result;
use tree_sitter::Node;

#[derive(Default)]
struct Access {
    populated: bool,
    updated: bool,
    read: bool,
}

impl Access {
    fn observe(&mut self, usage: Usage<'_>, family: Family, text: &str) -> Option<()> {
        let used = match usage.action {
            Action::Iterate | Action::Copy => {
                self.read = true;
                return Some(());
            }
            Action::Utility | Action::Replace => {
                self.populated = true;
                return Some(());
            }
            Action::Print | Action::Escape => return None,
            Action::Method { used, .. } => used,
        };
        let family = usage.family(family);
        let method = usage.name(text)?;
        match method {
            "add" | "addAll" | "addFirst" | "addLast" | "offer" | "put" | "putAll" | "set"
            | "push" | "merge" | "putIfAbsent" | "poll" => {
                self.populated = true;
                self.read |= used;
            }
            "remove" | "removeIf" | "removeAll" | "retainAll" | "sort" | "replace"
            | "replaceAll" => {
                self.updated = true;
                self.read |= used;
            }
            "clear" if family == Family::Map => self.populated = true,
            "clear" => self.updated = true,
            "forEach" | "isEmpty" => self.read = true,
            "size" | "get" | "getOrDefault" | "contains" | "containsKey" | "containsValue"
            | "containsAll" | "toString" | "hashCode" | "indexOf" | "lastIndexOf" | "peek"
            | "iterator" | "stream" | "parallelStream" | "toArray" | "keySet" | "entrySet"
            | "values" => self.read |= used,
            _ => return None,
        }
        Some(())
    }

    fn message(&self, name: &str) -> Option<String> {
        if self.populated {
            (!self.read)
                .then(|| format!("Contents of collection '{name}' are updated, but never queried"))
        } else if self.updated {
            Some(format!(
                "Update operations on empty collection '{name}' have no effect"
            ))
        } else {
            self.read.then(|| {
                format!(
                    "Contents of empty collection '{name}' are queried, but it's never populated"
                )
            })
        }
    }
}

pub(super) fn check(
    report: &mut Collector<'_>,
    text: &str,
    origin: Origin,
    name: Node<'_>,
    uses: &[Usage<'_>],
) -> Result<()> {
    if origin.seed == Seed::Immutable {
        return Ok(());
    }
    let mut access = Access {
        populated: origin.seed == Seed::Copied,
        ..Access::default()
    };
    for &usage in uses {
        if access.observe(usage, origin.family, text).is_none() {
            // An escape or unresolved binding can both populate and read.
            return Ok(());
        }
    }
    if let Some(message) = access.message(&text[name.byte_range()])
        && !suppression::java(name, text, name.start_byte(), BALANCE)
    {
        let at = report.lines.position(name.start_byte())?;
        let last = uses
            .iter()
            .map(|u| u.call().unwrap_or(u.object).end_byte())
            .max()
            .map(|end| report.lines.position(end))
            .transpose()?
            .unwrap_or(at);
        report.add_through(at, last, Severity::Warning, Some(BALANCE), message);
    }
    Ok(())
}
