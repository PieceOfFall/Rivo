//! Resolve the generated call, arguments and return value, then trace every
//! original reference through both edits. Snapshot-local symbol ids may change.
use super::{
    Selection,
    flow::{Flow, Output},
    render::Edit,
};
use crate::Stop;
use anyhow::Result;
use rivo_java::{Definition, RefId, Resolver, Snapshot, SymbolId};
use rivo_syntax::{Kind, Lang, syntax_tree};
use std::collections::BTreeMap;

fn changed() -> Stop {
    Stop::new(
        "changed_binding",
        "The edited source could not be proven to bind to the same declarations.",
    )
}

impl Selection<'_, '_> {
    pub(super) fn verify(
        &self,
        before: &mut Resolver<'_>,
        next: &Snapshot,
        edit: &Edit,
        flow: &Flow,
    ) -> Result<SymbolId> {
        let file = self.method.file;
        let unit = next.unit(file);
        if !unit.diagnostics.is_empty() {
            return Err(Stop::new("invalid_syntax", "Generated method did not parse.").into());
        }
        let symbols: BTreeMap<_, _> = unit
            .symbols
            .iter()
            .enumerate()
            .map(|(n, s)| {
                (
                    s.at.start,
                    SymbolId {
                        file,
                        local: n as u32,
                    },
                )
            })
            .collect();
        let helper = *symbols.get(&(edit.helper as u32)).ok_or_else(changed)?;
        let method = *symbols
            .get(&self.db.symbol(self.method).at.start)
            .ok_or_else(changed)?;
        if next.symbol(helper).kind != Kind::Method
            || next.symbol(helper).name != self.name
            || next.owner_type(helper) != next.owner_type(method)
            || next.symbol(helper).params.len() != flow.inputs.len()
        {
            return Err(changed().into());
        }
        let tree = syntax_tree(Lang::Java, &edit.text, self.budget)?;
        for id in [method, helper] {
            let span = next.symbol(id).at.range();
            let node = tree
                .root_node()
                .named_descendant_for_byte_range(span.start, span.end)
                .and_then(|n| n.parent())
                .filter(|p| p.kind() == "method_declaration")
                .ok_or_else(changed)?;
            if let Some(message) = rivo_inspect::verify_java_method(node, &edit.text, self.budget)?
            {
                return Err(Stop::new("control_flow", message)
                    .at(self.db.path(file), self.db.symbol(self.method).at)
                    .into());
            }
        }
        let mut after = Resolver::new(next);
        let mut resolve = |offset: usize| {
            next.reference_at(file, offset as u32)
                .and_then(|id| after.definition(id))
                .ok_or_else(changed)
        };
        if resolve(edit.call)? != helper.into() {
            return Err(Stop::new(
                "ambiguous_call",
                "The generated call does not resolve uniquely to the new method.",
            )
            .into());
        }
        let mapped = |d: Definition, inside: bool| -> Result<Definition> {
            if d.symbol.file != file {
                return Ok(d);
            }
            if inside && let Some(i) = flow.inputs.iter().position(|v| v.def == d) {
                return Ok(Definition {
                    symbol: helper,
                    parameter: Some(i as u32),
                });
            }
            let at = if !inside && matches!(&flow.output, Output::Declaration(v) if d==v.def) {
                edit.declaration.ok_or_else(changed)? as u32
            } else {
                edit.offset(self.db.symbol(d.symbol).at.start)
            };
            let symbol = *symbols.get(&at).ok_or_else(changed)?;
            if next.symbol(symbol).kind != self.db.symbol(d.symbol).kind
                || next.symbol(symbol).name != self.db.symbol(d.symbol).name
            {
                return Err(changed().into());
            }
            Ok(Definition { symbol, ..d })
        };
        for (&at, v) in edit.arguments.iter().zip(&flow.inputs) {
            if resolve(at)? != mapped(v.def, false)? {
                return Err(changed().into());
            }
        }
        if let Output::Declaration(v) | Output::Assignment(v) = &flow.output
            && resolve(edit.returned.ok_or_else(changed)?)? != mapped(v.def, true)?
        {
            return Err(changed().into());
        }
        if let Output::Assignment(v) = &flow.output
            && resolve(self.range.start)? != mapped(v.def, false)?
        {
            return Err(changed().into());
        }
        for (local, r) in self.db.unit(file).refs.iter().enumerate() {
            if local % 64 == 0 {
                self.budget.check()?;
            }
            let id = RefId {
                file,
                local: local as u32,
            };
            let inside = self.range.contains(&(r.at.start as usize));
            let expected = before
                .definition(id)
                .map(|d| mapped(d, inside))
                .transpose()?;
            let at = edit.offset(r.at.start);
            let id = next.reference_at(file, at).ok_or_else(changed)?;
            let new = next.reference(id);
            if r.name != new.name || r.kind != new.kind || after.definition(id) != expected {
                return Err(Stop::new(
                    "changed_binding",
                    format!("The binding of '{}' would change.", r.name),
                )
                .at(self.db.path(file), r.at)
                .into());
            }
        }
        Ok(helper)
    }
}
