//! Checks on resolved method invocations. Discarding the result of a
//! non-void call is legal Java, including in a void-compatible lambda.
mod contracts;
mod platform;
mod reads;
mod writes;
pub(crate) use reads::{ReadKind, read_kind};

use crate::{Collector, Severity, suppression};
use anyhow::Result;
use rivo_java::{RefId, Resolver};
use rivo_syntax::Expr;
use tree_sitter::Node;

const IGNORED: &str = "IgnoreResultOfCall";

impl Collector<'_> {
    pub(super) fn result_check_enabled(&self) -> bool {
        [IGNORED, writes::RULE].into_iter().any(|rule| {
            self.profile
                .level(rule, Severity::Warning)
                .is_some_and(|s| s >= self.minimum)
        })
    }

    pub(super) fn discarded_result(
        &mut self,
        resolver: &mut Resolver<'_>,
        file: u32,
        root: Node<'_>,
        call: Node<'_>,
        text: &str,
    ) -> Result<()> {
        let Some(parent) = call.parent() else {
            return Ok(());
        };
        if !matches!(
            parent.kind(),
            "expression_statement" | "lambda_expression" | "for_statement"
        ) {
            return Ok(());
        }
        if parent.kind() == "expression_statement" && yields_switch_value(parent) {
            return Ok(());
        }
        if parent.kind() == "for_statement" && parent.child_by_field_name("condition") == Some(call)
        {
            return Ok(());
        }
        let Some(name) = call.child_by_field_name("name") else {
            return Ok(());
        };
        let Some(site) = resolver.db.reference_at(file, name.start_byte() as u32) else {
            return Ok(());
        };
        let r = resolver.db.reference(site);
        let candidates = Candidates {
            platform: platform::possible(&r.name),
            declared: contracts::possible(resolver.db, site),
            enhanced: self.enhanced,
        };
        let writes = call
            .child_by_field_name("object")
            .map(crate::source::unparen)
            .is_some_and(|n| {
                matches!(n.kind(), "object_creation_expression" | "method_invocation")
            });
        if parent.kind() == "expression_statement"
            && let Some(receiver) = call.child_by_field_name("object")
            && receiver.kind() == "identifier"
        {
            writes::local::check(self, resolver, site, root, receiver, text)?;
        }
        if !candidates.platform && !candidates.declared && !writes {
            return Ok(());
        }
        if parent.kind() == "lambda_expression"
            && !resolver.functional_returns_void(file, r.owner(), parent.start_byte() as u32)
        {
            return Ok(());
        }
        if writes {
            writes::check(self, resolver, file, call, text)?;
        }
        let Some(owner) = expected_owner(resolver, site, root, call, text, candidates) else {
            return Ok(());
        };
        if !suppression::java(call, text, name.start_byte(), IGNORED) {
            self.add(
                self.lines.position(name.start_byte())?,
                Severity::Warning,
                Some(IGNORED),
                format!("Result of '{owner}.{}()' is ignored", r.name),
            );
        }
        Ok(())
    }
}

/// The Java grammar wraps a switch rule expression in an expression
/// statement even when the switch as a whole supplies a value (JLS 15.28).
fn yields_switch_value(statement: Node<'_>) -> bool {
    let Some(rule) = statement.parent().filter(|n| n.kind() == "switch_rule") else {
        return false;
    };
    let Some(switch) = rule.parent().and_then(|block| block.parent()) else {
        return false;
    };
    !crate::source::switch_statement(switch)
}

struct Candidates {
    platform: bool,
    declared: bool,
    enhanced: bool,
}

fn expected_owner(
    resolver: &mut Resolver<'_>,
    site: RefId,
    root: Node<'_>,
    call: Node<'_>,
    text: &str,
    candidates: Candidates,
) -> Option<String> {
    let Candidates {
        platform,
        declared,
        enhanced,
    } = candidates;
    let db = resolver.db;
    let reference = db.reference(site);
    // A method in scope may shadow a static import of a platform method.
    if reference.receiver == Expr::Unqualified
        && !db.named(&reference.name).is_empty()
        && let Some(target) = resolver.definition(site)
        && !db.path(target.symbol.file).contains("!/")
    {
        return contracts::declared(resolver, site.file, target.symbol, root, call, enhanced);
    }
    if platform && let Some(api) = resolver.api_method(site, None) {
        let owner = platform::check(&api, resolver.db.release(site.file))?;
        if api.name.starts_with("parse") && contracts::used_for_validation(call, text) {
            return None;
        }
        return Some(owner.to_owned());
    }
    if !declared {
        return None;
    }
    let target = resolver.definition(site)?;
    contracts::declared(resolver, site.file, target.symbol, root, call, enhanced)
}
