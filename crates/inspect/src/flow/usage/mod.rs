//! Reaching definitions for local inspection hints. This pass has its own
//! budget and never changes Java reachability, type checks or refactoring.
mod events;
mod reaching;
mod report;
mod syntax;

use super::{Node, children};
use crate::{Collector, Severity};
pub(super) use reaching::Reaching;
use rivo_java::{Snapshot, SymbolId};
use rivo_syntax::Unit;
use std::ops::Range;

const LIMIT: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Local,
    Parameter,
    Pattern,
    Other,
}

struct Variable<'s> {
    at: usize,
    name: &'s str,
    kind: Kind,
    annotated: bool,
    alias: Option<usize>,
    immediate: Option<usize>,
    first_read: Option<usize>,
    reads: usize,
    writes: usize,
    last_read_step: usize,
}

enum Value {
    Entry,
    Initial(Range<usize>),
    Assignment {
        at: usize,
        rhs: Range<usize>,
        same: bool,
    },
    Postfix(Range<usize>),
    Prefix,
}

struct Definition {
    var: usize,
    slot: usize,
    value: Value,
    used: bool,
}

pub(super) struct Usage<'s> {
    unit: &'s Unit,
    parameter_hints: bool,
    vars: Vec<Variable<'s>>,
    defs: Vec<Definition>,
    exhausted: bool,
}

impl<'s> Usage<'s> {
    pub(super) fn for_method(
        report: &Collector<'_>,
        db: &'s Snapshot,
        file: u32,
        method: Option<SymbolId>,
    ) -> Option<Self> {
        if !report::RULES.iter().any(|id| {
            report
                .profile
                .level(id, Severity::Warning)
                .is_some_and(|s| s >= report.minimum)
        }) {
            return None;
        }
        let parameter_hints = method.is_some_and(|id| {
            let s = db.symbol(id);
            !s.has_flag("public") && !s.has_flag("protected") && s.annotated("Override").is_none()
        });
        Some(Self {
            unit: db.unit(file),
            parameter_hints,
            vars: vec![],
            defs: vec![],
            exhausted: false,
        })
    }

    fn define(&mut self, path: &mut Reaching, slot: usize, var: usize, value: Value) {
        if self.defs.len() >= LIMIT {
            self.exhausted = true;
            return;
        }
        path.define(slot, self.defs.len());
        self.defs.push(Definition {
            var,
            slot,
            value,
            used: false,
        });
    }

    fn read(
        &mut self,
        path: &Reaching,
        var: usize,
        slot: usize,
        at: usize,
        step: usize,
        exposed: bool,
    ) {
        let local = &mut self.vars[var];
        if exposed {
            local.reads += 1;
            local.first_read.get_or_insert(at);
        }
        local.last_read_step = step;
        self.consume(path, slot);
    }

    fn consume(&mut self, path: &Reaching, slot: usize) {
        for id in path.at(slot) {
            self.defs[id].used = true;
        }
    }
}
