//! Recognize a receiver mutation only for a setter with a source assignment
//! from its formal parameter to a field of this instance.
use super::{Key, Place, Transition, Visitor, last};
use anyhow::Result;
use rivo_java::{Definition, RefId, Resolver, SymbolId};
use rivo_syntax::Kind;
use tree_sitter::Node;

fn direct_store(r: &mut Resolver<'_>, method: SymbolId, root: Node<'_>) -> bool {
    let s = r.db.symbol(method);
    let Some(name) = root.named_descendant_for_byte_range(s.at.start as usize, s.at.end as usize)
    else {
        return false;
    };
    let Some(decl) = name.parent() else {
        return false;
    };
    let Some(body) = decl
        .child_by_field_name("body")
        .or_else(|| super::child(decl, "function_body"))
    else {
        return false;
    };
    let block = super::child(body, "block").unwrap_or(body);
    for line in block.named_children(&mut block.walk()) {
        let expr = if line.kind() == "expression_statement" {
            line.named_child(0).unwrap_or(line)
        } else {
            line
        };
        if !matches!(expr.kind(), "assignment_expression" | "assignment") {
            continue;
        }
        let Some(right) = expr
            .child_by_field_name("right")
            .filter(|v| v.kind() == "identifier")
        else {
            continue;
        };
        let Some(left) = expr.child_by_field_name("left") else {
            continue;
        };
        let field = match left.kind() {
            "identifier" => Some(left),
            "field_access" | "navigation_expression"
                if left
                    .named_child(0)
                    .is_some_and(|n| matches!(n.kind(), "this" | "this_expression")) =>
            {
                last(left)
            }
            _ => None,
        };
        let Some(field) = field else { continue };
        let Some(src) = r.db.reference_at(method.file, right.start_byte() as u32) else {
            continue;
        };
        let Some(dest) = r.db.reference_at(method.file, field.start_byte() as u32) else {
            continue;
        };
        if r.definition(src)
            != Some(Definition {
                symbol: method,
                parameter: Some(0),
            })
        {
            continue;
        }
        if let Some(d) = r.definition(dest)
            && d.parameter.is_none()
            && r.db.symbol(d.symbol).kind == Kind::Field
            && !r.db.symbol(d.symbol).has_flag("static")
            && r.db.owner_type(d.symbol) == r.db.owner_type(method)
        {
            return true;
        }
    }
    false
}

impl Visitor<'_, '_> {
    pub(super) fn setter(
        &mut self,
        base: &[Key],
        method: SymbolId,
        site: RefId,
        place: Place,
    ) -> Result<()> {
        let &[prev] = base else { return Ok(()) };
        let (Key::Value(d) | Key::Write(d, _)) = prev else {
            return Ok(());
        };
        let db = self.flow.resolver.db;
        if d.parameter.is_none() && db.symbol(d.symbol).kind != Kind::Local {
            return Ok(());
        }
        let setter = db.symbol(method);
        if !setter.name.starts_with("set") || setter.params.len() != 1 || setter.has_flag("static")
        {
            return Ok(());
        }
        let file = method.file;
        if !self.flow.scanned_setters.contains(&file) {
            if !self.flow.reserve(file) {
                return Ok(());
            }
            let text = db.files[file as usize].checked_text(self.flow.project)?;
            let unit = db.unit(file);
            let tree = rivo_syntax::syntax_tree(unit.lang, &text, self.flow.budget)?;
            for (n, s) in unit.symbols.iter().enumerate() {
                self.flow.budget.check()?;
                if s.kind != Kind::Method || s.params.len() != 1 || !s.name.starts_with("set") {
                    continue;
                }
                let id = SymbolId {
                    file,
                    local: n as u32,
                };
                if direct_store(&mut self.flow.resolver, id, tree.root_node()) {
                    self.flow.setters.insert(id);
                }
            }
            self.flow.scanned_setters.insert(file);
        }
        if self.flow.setters.contains(&method) {
            let after = Key::Write(d, place);
            let input = Key::Value(Definition {
                symbol: method,
                parameter: Some(0),
            });
            self.edge(prev, after, "objectState", place, Transition::Local);
            self.edge(
                input,
                after,
                "receiverWrite",
                place,
                Transition::Result(site),
            );
            self.versions.insert(d, after);
        }
        Ok(())
    }
}
