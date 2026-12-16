use super::{Key, Transition, Visitor, child, last};
use anyhow::Result;
use rivo_java::Definition;
use tree_sitter::Node;

impl Visitor<'_, '_> {
    pub(super) fn call(&mut self, n: Node<'_>, depth: usize) -> Result<Vec<Key>> {
        let mut receiver = n.child_by_field_name("object");
        let mut name = n
            .child_by_field_name("name")
            .or_else(|| n.child_by_field_name("type"));
        if n.kind() == "call_expression" {
            name = n.named_child(0);
            if let Some(nav) = name.filter(|t| t.kind() == "navigation_expression") {
                receiver = nav.named_child(0);
                name = last(nav);
            }
        }
        let base = if let Some(o) = receiver {
            self.visit(o, depth)?
        } else {
            vec![]
        };
        let mut inputs = vec![];
        if let Some(args) = n
            .child_by_field_name("arguments")
            .or_else(|| child(n, "value_arguments"))
        {
            for a in args.named_children(&mut args.walk()) {
                if a.is_extra() {
                    continue;
                }
                let mut label = None;
                let mut arg = a;
                if a.kind() == "value_argument"
                    && let Some(expr) = last(a)
                {
                    if a.named_child_count() > 1
                        && let Some(first) = a.named_child(0).filter(|n| n.kind() == "identifier")
                    {
                        label = self.source.get(first.byte_range()).map(str::to_owned);
                    }
                    arg = expr;
                }
                inputs.push((self.visit(arg, depth)?, label, self.site(arg)));
            }
        }
        let Some(site) = name.and_then(|t| self.reference(t)) else {
            return Ok(inputs
                .into_iter()
                .flat_map(|(v, _, _)| v)
                .chain(base)
                .collect());
        };
        let result = Key::Call(site);
        let place = super::Place::at(self.flow.resolver.db, site);
        let resolved = self.flow.resolver.definition(site);
        let mut targets = vec![];
        if let Some(def) = resolved {
            let id = def.symbol;
            self.flow.graph.calls.insert(site, id);
            if self.flow.resolver.db.symbol(id).kind.callable() {
                targets.push(id);
                targets.extend(self.flow.spring.dispatch(
                    &mut self.flow.resolver,
                    site,
                    id,
                    self.flow.budget,
                )?);
            }
        }
        if targets.is_empty() {
            self.flow.graph.opaque.insert(site);
            self.connect(base, result, "opaqueReceiver", place);
            for (values, _, pos) in inputs {
                self.connect(values, result, "opaqueArgument", pos);
            }
        } else {
            if targets.len() > 64 {
                self.flow.graph.truncated = true;
            }
            for target in targets.into_iter().take(64) {
                self.setter(&base, target, site, place)?;
                let s = self.flow.resolver.db.symbol(target);
                let params = &s.params;
                for (index, (sources, label, pos)) in inputs.iter().enumerate() {
                    let index = if let Some(name) = label {
                        params.iter().position(|p| p.name == *name)
                    } else if index < params.len() {
                        Some(index)
                    } else if params.last().is_some_and(|p| p.ty.ends_with("...")) {
                        Some(params.len() - 1)
                    } else {
                        None
                    };
                    let Some(index) = index else { continue };
                    let param = Key::Value(Definition {
                        symbol: target,
                        parameter: Some(index as u32),
                    });
                    for &src in sources {
                        self.edge(src, param, "argument", *pos, Transition::Argument(site));
                    }
                }
                if s.ty != "void" && s.ty != "Unit" {
                    self.edge(
                        Key::Value(target.into()),
                        result,
                        "callResult",
                        place,
                        Transition::Result(site),
                    );
                }
            }
        }
        Ok(vec![result])
    }
}
