//! Handler reachability and precise rethrow (JLS 11.2.2). Exceptions from
//! one catch can reach an enclosing try, never a sibling handler.
use super::{Analysis, Effects, Node, children};
use anyhow::Result;

impl Analysis<'_, '_> {
    pub(super) fn attempt(&mut self, n: Node<'_>, outer: &mut Effects, depth: usize) -> Result<()> {
        let mut pending = Effects {
            evidence_needed: outer.evidence_needed
                || children(n).any(|c| c.kind() == "catch_clause"),
            ..Effects::default()
        };
        if let Some(resources) = n.child_by_field_name("resources") {
            for resource in children(resources).filter(|n| n.kind() == "resource") {
                self.visit(resource, &mut pending, depth)?;
                if let Some(ty) = resource.child_by_field_name("type") {
                    let close = self.r.resource_exceptions(self.owner, self.raw(ty));
                    self.record(
                        &mut pending,
                        ty.start_byte(),
                        close,
                        Some(resource.byte_range()),
                    );
                } else {
                    pending.unknown = true;
                }
            }
        }
        if let Some(block) = n.child_by_field_name("body") {
            self.visit(block, &mut pending, depth)?;
        }
        let mut handlers = Effects {
            evidence_needed: outer.evidence_needed,
            ..Effects::default()
        };
        let mut caught = vec![];
        for clause in children(n).filter(|c| c.kind() == "catch_clause") {
            self.budget.check()?;
            if caught.len() > 256 {
                outer.unknown = true;
                return Ok(());
            }
            let Some(param) = children(clause).find(|c| c.kind() == "catch_formal_parameter")
            else {
                continue;
            };
            let Some(block) = clause.child_by_field_name("body") else {
                continue;
            };
            let alternatives = self.catch_types(param, &pending, &caught, n.byte_range());
            if alternatives
                .iter()
                .any(|ty| self.subtype(ty, "Throwable").is_none())
            {
                pending.unknown = true;
            }
            let precise = self.intercept(&mut pending, &alternatives);
            let keep = self.rethrows.len();
            if let Some(name) = param.child_by_field_name("name") {
                let name = self.raw(name);
                let types = if assigned(block, self.text, name) {
                    alternatives.clone()
                } else {
                    precise
                };
                self.rethrows.push((name, types));
            }
            self.visit(block, &mut handlers, depth)?;
            self.rethrows.truncate(keep);
            caught.extend(alternatives);
        }
        if let Some(block) = children(n)
            .find(|c| c.kind() == "finally_clause")
            .and_then(|clause| children(clause).find(|n| n.kind() == "block"))
        {
            self.visit(block, outer, depth)?;
            if self.abrupt_finally.contains(&block.start_byte()) {
                return Ok(());
            }
        }
        outer.extend(pending);
        outer.extend(handlers);
        Ok(())
    }

    fn catch_types(
        &mut self,
        param: Node<'_>,
        effects: &Effects,
        previous: &[String],
        within: std::ops::Range<usize>,
    ) -> Vec<String> {
        let mut alternatives = Vec::<String>::new();
        let mut anchors = vec![];
        let mut candidates = vec![];
        let Some(list) = children(param).find(|n| n.kind() == "catch_type") else {
            return alternatives;
        };
        for part in children(list).take(64) {
            let at = part.start_byte();
            anchors.push(at);
            let ty = self.r.exception_type(self.owner, self.raw(part));
            if !self.check_type(at, &ty) {
                alternatives.push(ty);
                continue;
            }
            let related = alternatives.iter().enumerate().find_map(|(index, other)| {
                if self.subtype(other, &ty) == Some(true) {
                    Some((anchors[index], other, &ty))
                } else if self.subtype(&ty, other) == Some(true) {
                    Some((at, &ty, other))
                } else {
                    None
                }
            });
            if let Some((at, sub, sup)) = related {
                self.issue(
                    at,
                    format!(
                        "Types in multi-catch must be disjoint: '{sub}' is a subclass of '{sup}'"
                    ),
                );
            } else if previous
                .iter()
                .any(|old| self.subtype(&ty, old) == Some(true))
            {
                self.issue(at, format!("Exception '{ty}' has already been caught"));
            } else if !effects.unknown
                && self.r.checked_exception(self.owner.file, &ty)
                && self.subtype("RuntimeException", &ty) == Some(false)
                && self.subtype("Error", &ty) == Some(false)
                && !effects
                    .sites
                    .iter()
                    .flat_map(|site| &site.types)
                    .any(|raised| {
                        self.subtype(raised, &ty) != Some(false)
                            || self.subtype(&ty, raised) != Some(false)
                    })
            {
                candidates.push((at, ty.clone()));
            }
            alternatives.push(ty);
        }
        if !candidates.is_empty() && self.unreachable.len() < 1000 {
            self.unreachable
                .push(super::Unreachable { within, candidates });
        }
        alternatives
    }

    fn intercept(&self, pending: &mut Effects, alternatives: &[String]) -> Vec<String> {
        let mut precise = Vec::<String>::new();
        for site in &mut pending.sites {
            site.types.retain(|ty| {
                let mut escapes = true;
                for handler in alternatives {
                    let subset = if self.subtype(ty, handler) != Some(false) {
                        escapes = false;
                        ty
                    } else if self.subtype(handler, ty) == Some(true) {
                        handler
                    } else {
                        continue;
                    };
                    if !precise
                        .iter()
                        .any(|other| self.subtype(subset, other) == Some(true))
                    {
                        precise.retain(|other| self.subtype(other, subset) != Some(true));
                        precise.push(subset.clone());
                    }
                }
                escapes
            });
        }
        pending.sites.retain(|site| !site.types.is_empty());
        precise
    }
}

fn assigned(block: Node<'_>, text: &str, name: &str) -> bool {
    let mut stack = vec![block];
    while let Some(node) = stack.pop() {
        if node.kind() == "assignment_expression"
            && node
                .child_by_field_name("left")
                .is_some_and(|left| &text[left.byte_range()] == name)
        {
            return true;
        }
        stack.extend(children(node).filter(|n| n.named_child_count() > 0));
    }
    false
}
