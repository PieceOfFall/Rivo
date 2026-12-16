//! A single insertion followed by one replacement. Track moved tokens in
//! the initializer separately from the tokens shifted by the insertion.
use super::Selection;
use crate::Stop;
use anyhow::Result;
use rivo_java::{Definition, RefId, Resolver, Snapshot, SymbolId};
use rivo_syntax::{Kind, Lang, syntax_tree};
use std::collections::BTreeMap;

pub(super) struct Edit {
    pub text: String,
    declaration: usize,
    initializer: usize,
    anchor: usize,
    inserted: usize,
    usage: usize,
}

fn changed() -> Stop {
    Stop::new(
        "changed_binding",
        "A reference or inferred type would change after extraction.",
    )
}

impl Selection<'_, '_> {
    pub(super) fn render(&self, anchor: usize, ty: &str) -> Edit {
        let text = self.text;
        let region = self.expr.byte_range();
        let before = &text[..anchor];
        let indent = before.rsplit('\n').next().unwrap_or("");
        let sep = if indent.trim_matches([' ', '\t']).is_empty() {
            let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
            format!("{eol}{indent}")
        } else {
            " ".into()
        };
        let mut out =
            String::with_capacity(text.len() + ty.len() + 2 * self.name.len() + sep.len() + 16);
        out.push_str(before);
        out.push_str("final ");
        out.push_str(ty);
        out.push(' ');
        let declaration = out.len();
        out.push_str(self.name);
        out.push_str(" = ");
        let initializer = out.len();
        out.push_str(&text[region.clone()]);
        out.push(';');
        out.push_str(&sep);
        let inserted = out.len() - anchor;
        out.push_str(&text[anchor..region.start]);
        let usage = out.len();
        out.push_str(self.name);
        out.push_str(&text[region.end..]);
        Edit {
            text: out,
            declaration,
            initializer,
            anchor,
            inserted,
            usage,
        }
    }

    pub(super) fn verify(
        &self,
        before: &mut Resolver<'_>,
        overlay: &Snapshot,
        edit: &Edit,
        ty: &str,
    ) -> Result<()> {
        let file = self.method.file;
        let original = self.db.unit(file);
        let unit = overlay.unit(file);
        if !unit.diagnostics.is_empty() {
            return Err(Stop::new(
                "invalid_syntax",
                "The local declaration would introduce a syntax error.",
            )
            .into());
        }
        let symbols: BTreeMap<_, _> = unit
            .symbols
            .iter()
            .enumerate()
            .map(|(local, s)| {
                (
                    s.at.start,
                    SymbolId {
                        file,
                        local: local as u32,
                    },
                )
            })
            .collect();
        let local = *symbols
            .get(&(edit.declaration as u32))
            .ok_or_else(changed)?;
        let decl = overlay.symbol(local);
        if decl.kind != Kind::Local || decl.name != self.name {
            return Err(changed().into());
        }
        let usage = overlay
            .reference_at(file, edit.usage as u32)
            .ok_or_else(changed)?;
        let mut after = Resolver::new(overlay);
        if after.definition(usage) != Some(local.into())
            || after.inferred_type(usage).as_deref() != Some(ty)
        {
            return Err(changed().into());
        }
        let method = self.db.symbol(self.method);
        let tree = syntax_tree(Lang::Java, &edit.text, self.budget)?;
        let at = method.at.range();
        let node = tree
            .root_node()
            .named_descendant_for_byte_range(at.start, at.end)
            .and_then(|n| n.parent())
            .filter(|n| n.kind() == "method_declaration")
            .ok_or_else(changed)?;
        if let Some(message) = rivo_inspect::verify_java_method(node, &edit.text, self.budget)? {
            return Err(Stop::new("control_flow", message)
                .at(self.db.path(file), method.at)
                .into());
        }
        let region = self.expr.byte_range();
        let map = |old: u32| {
            let byte = old as usize;
            (if byte < edit.anchor {
                byte
            } else if byte < region.start {
                byte + edit.inserted
            } else if byte < region.end {
                edit.initializer + (byte - region.start)
            } else {
                edit.usage + self.name.len() + (byte - region.end)
            }) as u32
        };
        let definition = |d: Definition| -> Result<Definition> {
            if d.symbol.file != file {
                return Ok(d);
            }
            let old = self.db.symbol(d.symbol);
            let symbol = *symbols.get(&map(old.at.start)).ok_or_else(changed)?;
            let new = overlay.symbol(symbol);
            if new.kind != old.kind || new.name != old.name {
                return Err(changed().into());
            }
            Ok(Definition { symbol, ..d })
        };
        for (local, r) in original.refs.iter().enumerate() {
            if local % 64 == 0 {
                self.budget.check()?;
            }
            if !method.extent.contains(&r.at.start) {
                continue;
            }
            let id = RefId {
                file,
                local: local as u32,
            };
            let expected = before.definition(id).map(definition).transpose()?;
            let other = overlay
                .reference_at(file, map(r.at.start))
                .ok_or_else(changed)?;
            let now = overlay.reference(other);
            if r.name != now.name || r.kind != now.kind || after.definition(other) != expected {
                return Err(changed()
                    .with("reference", r.name.as_str().into())
                    .at(self.db.path(file), r.at)
                    .into());
            }
        }
        Ok(())
    }
}
