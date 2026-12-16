//! Java exception checking. Sites carry their own anchors through enclosing
//! handlers. Deferred calls and lambda bodies have independent throws clauses.
mod handlers;
mod initialization;
mod sites;

use crate::{Collector, Severity, flow::children};
use anyhow::Result;
use rivo_core::Budget;
use rivo_java::{Resolver, SymbolId};
use std::ops::Range;
use tree_sitter::Node;

#[derive(Default)]
struct Effects {
    sites: Vec<Site>,
    // Missing dependencies can hide a valid reason for a checked catch.
    unknown: bool,
    evidence_needed: bool,
}

struct Site {
    at: usize,
    types: Vec<String>,
    closing: Option<Range<usize>>,
    invocation: Option<Range<usize>>,
}

struct Unreachable {
    within: Range<usize>,
    candidates: Vec<(usize, String)>,
}

impl Effects {
    fn extend(&mut self, mut inner: Self) {
        self.unknown |= inner.unknown;
        self.sites.append(&mut inner.sites);
    }
}

struct Analysis<'a, 'db> {
    text: &'a str,
    budget: &'a Budget,
    r: &'a mut Resolver<'db>,
    owner: SymbolId,
    abrupt_finally: &'a [usize],
    rethrows: Vec<(&'a str, Vec<String>)>,
    errors: Vec<(usize, String)>,
    unreachable: Vec<Unreachable>,
    steps: usize,
}

pub(super) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    owner: SymbolId,
    node: Node<'_>,
    text: &str,
    abrupt_finally: &[usize],
) -> Result<()> {
    let mut analysis = Analysis {
        text,
        budget: report.budget,
        r,
        owner,
        abrupt_finally,
        rethrows: vec![],
        errors: vec![],
        unreachable: vec![],
        steps: 0,
    };
    let declared = analysis.r.declared_exceptions(owner);
    if !declared.is_empty() {
        analysis.declarations(node, &declared);
    }
    if let Some(body) = node.child_by_field_name("body")
        && analysis.r.db.symbol(owner).kind.is_type()
    {
        analysis.class(node, body)?;
    } else if let Some(body) = node.child_by_field_name("body") {
        let mut effects = Effects::default();
        if node.kind() == "constructor_declaration" {
            analysis.delegate(node, body, &mut effects);
        }
        analysis.visit(body, &mut effects, 0)?;
        if analysis
            .r
            .db
            .symbol(owner)
            .annotated("SneakyThrows")
            .is_none()
        {
            analysis.finish(effects, &declared);
        }
    }
    // Resolve secondary diagnostics bottom-up, after the enclosing method
    // has accepted or rejected the remaining throws from each try.
    analysis.unreachable.sort_by_key(|u| u.within.len());
    for group in std::mem::take(&mut analysis.unreachable) {
        if !analysis
            .errors
            .iter()
            .any(|(at, _)| group.within.contains(at))
        {
            for (at, ty) in group.candidates {
                analysis.issue(
                    at,
                    format!("Exception '{ty}' is never thrown in the corresponding try block"),
                );
            }
        }
    }
    for (at, message) in analysis.errors {
        report.add(report.lines.position(at)?, Severity::Error, None, message);
    }
    Ok(())
}

impl<'s> Analysis<'s, '_> {
    fn raw(&self, node: Node<'_>) -> &'s str {
        &self.text[node.byte_range()]
    }

    fn issue(&mut self, at: usize, message: String) {
        if self.errors.len() < 1000 {
            self.errors.push((at, message));
        }
    }

    fn subtype(&self, from: &str, to: &str) -> Option<bool> {
        if from == to {
            return Some(true);
        }
        let upper = self.r.exception_bound(self.owner, from);
        self.r
            .exception_is_a(self.owner.file, upper.as_deref().unwrap_or(from), to)
    }

    fn checked(&self, ty: &str) -> bool {
        let upper = self.r.exception_bound(self.owner, ty);
        self.r
            .checked_exception(self.owner.file, upper.as_deref().unwrap_or(ty))
    }

    fn check_type(&mut self, at: usize, ty: &str) -> bool {
        match self.subtype(ty, "Throwable") {
            Some(false) => {
                self.issue(
                    at,
                    format!("Incompatible types. Found: '{ty}', required: 'java.lang.Throwable'"),
                );
                false
            }
            valid => valid == Some(true),
        }
    }

    fn declarations(&mut self, node: Node<'_>, declared: &[String]) {
        let Some(list) = children(node).find(|n| n.kind() == "throws") else {
            return;
        };
        let contracts = self.r.overridden_contracts(self.owner);
        for (n, ty) in children(list).zip(declared) {
            let at = n.start_byte();
            if !self.check_type(at, ty) || !self.checked(ty) {
                continue;
            }
            if let Some((parent, _)) = contracts
                .iter()
                .find(|(_, allowed)| self.unhandled(ty, allowed))
                && let Some(class) = self.r.db.owner_type(self.owner)
            {
                let name = self.r.db.short_signature(self.owner);
                let class = self.r.db.fqn(class);
                self.issue(at, format!("'{name}' in '{class}' clashes with '{name}' in '{parent}'; overridden method does not throw '{ty}'"));
            }
        }
    }

    fn unhandled(&self, ty: &str, allowed: &[String]) -> bool {
        allowed
            .iter()
            .all(|other| self.subtype(ty, other) == Some(false))
    }

    fn finish(&mut self, mut effects: Effects, allowed: &[String]) {
        for site in &mut effects.sites {
            site.types.retain(|ty| self.unhandled(ty, allowed));
        }
        for site in &effects.sites {
            if site.types.is_empty() {
                continue;
            }
            if site.invocation.as_ref().is_some_and(|expr| {
                effects.sites.iter().any(|child| {
                    child.at != site.at && !child.types.is_empty() && expr.contains(&child.at)
                })
            }) {
                continue;
            }
            let resource =
                if let Some(range) = &site.closing {
                    // An initializer that did not succeed cannot be closed.
                    if effects.sites.iter().any(|s| {
                        s.closing.is_none() && !s.types.is_empty() && range.contains(&s.at)
                    }) {
                        continue;
                    }
                    " from auto-closeable resource"
                } else {
                    ""
                };
            let suffix = if site.types.len() > 1 { "s" } else { "" };
            self.issue(
                site.at,
                format!(
                    "Unhandled exception{suffix}{resource}: {}",
                    site.types.join(", ")
                ),
            );
        }
    }

    fn record(
        &self,
        effects: &mut Effects,
        at: usize,
        types: Option<Vec<String>>,
        closing: Option<Range<usize>>,
    ) {
        if let Some(mut types) = types {
            types.retain(|ty| self.checked(ty));
            if !types.is_empty() {
                effects.sites.push(Site {
                    at,
                    types,
                    closing,
                    invocation: None,
                });
            }
        } else {
            effects.unknown = true;
        }
    }
}
