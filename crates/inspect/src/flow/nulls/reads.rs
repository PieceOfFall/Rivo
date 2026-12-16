//! Reuse only a resolved, zero-argument source getter or an explicitly
//! pure call. Unknown mutations clear all reads of mutable fields.
use super::{Flow, Node, Resolver, bare, facts::Read, operator};
use crate::calls::{ReadKind, read_kind};
use rivo_java::SymbolId;

impl Flow<'_> {
    pub(super) fn repeatable_read(&self, call: Node<'_>, method: SymbolId) -> Option<Read> {
        let checks = self.checks.as_ref()?;
        let db = checks.db;
        let immutable = read_kind(db, method)? == ReadKind::Immutable;
        let declaration = db.symbol(method);
        let receiver = match call.child_by_field_name("object").map(bare) {
            _ if declaration.has_flag("static") => None,
            None => None,
            Some(n) if n.kind() == "this" => None,
            Some(n) => Some(self.slot(n)?),
        };
        Some(Read {
            method,
            receiver,
            immutable,
        })
    }

    pub(super) fn read_key(&self, n: Node<'_>) -> Option<Read> {
        self.checks.as_ref()?.reads.get(&bare(n).id()).copied()
    }

    pub(super) fn guarded_read(&self, n: Node<'_>) -> Option<(Read, bool)> {
        match n.kind() {
            "binary_expression" if matches!(operator(n), Some("==" | "!=")) => {
                let left = bare(n.child_by_field_name("left")?);
                let right = bare(n.child_by_field_name("right")?);
                let key = match (left.kind(), right.kind()) {
                    ("null_literal", _) => self.read_key(right)?,
                    (_, "null_literal") => self.read_key(left)?,
                    _ => return None,
                };
                Some((key, operator(n) == Some("==")))
            }
            "method_invocation" => {
                let is_null = self.objects_arg(n, "isNull");
                let arg = is_null.or_else(|| self.objects_arg(n, "nonNull"))?;
                Some((self.read_key(arg)?, is_null.is_some()))
            }
            _ => None,
        }
    }

    /// Used both while evaluating an expression and while widening at
    /// loop entry, before the invocation nodes have been visited.
    fn preserves_reads(&self, call: Node<'_>, before_loop: bool) -> Option<bool> {
        if self.read_key(call).is_some() {
            return Some(true);
        }
        let checks = self.checks.as_ref()?;
        let name = call.child_by_field_name("name")?;
        let id = checks
            .db
            .reference_at(checks.file, name.start_byte() as u32)?;
        let site = checks.db.reference(id);
        let mut resolver = Resolver::new(checks.db);
        if before_loop
            && site.args.is_empty()
            && let Some(target) = resolver.definition(id)
        {
            return Some(self.repeatable_read(call, target.symbol).is_some());
        }
        if matches!(
            site.name.as_str(),
            "equals" | "length" | "isEmpty" | "hashCode"
        ) && let Some(api) = resolver.api_method(id, None)
            && api.owner == "java.lang.String"
        {
            return Some(true);
        }
        Some(
            matches!(site.name.as_str(), "nonNull" | "isNull" | "requireNonNull")
                && site.args.len() == 1
                && self.objects_arg(call, &site.name).is_some(),
        )
    }

    pub(super) fn call_effect(&mut self, n: Node<'_>, before_loop: bool) {
        if self.path.facts.has_reads()
            && matches!(n.kind(), "method_invocation" | "object_creation_expression")
            && self.preserves_reads(n, before_loop) != Some(true)
        {
            self.path.facts.invalidate_reads();
        }
    }
}
