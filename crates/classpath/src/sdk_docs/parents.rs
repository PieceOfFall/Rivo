//! Discover the nearest matching declarations separately for each parent.
//! A concrete class can simultaneously override a superclass method and
//! implement a method from one or more interfaces.
use super::{Doc, links::inputs};
use anyhow::Result;
use rivo_java::documentation::code_link;
use rivo_java_se::generics;
use rivo_syntax::Kind;
use std::collections::HashSet;

impl Doc<'_> {
    pub(super) fn parents(&self) -> Result<Vec<(&'static str, String)>> {
        let s = self.symbol();
        if s.kind != Kind::Method || s.has_flag("static") || s.has_flag("private") {
            return Ok(vec![]);
        }
        let Some(owner) = generics::class_for_inheritance(&self.target.owner, self.release) else {
            return Ok(vec![]);
        };
        let mut specified = vec![];
        let mut overrides = vec![];
        let params = s
            .params
            .iter()
            .map(|p| self.qualified(&p.ty))
            .collect::<Vec<_>>();
        let mut pending: Vec<_> = owner.parents.iter().rev().map(|p| p.name.clone()).collect();
        let mut seen = HashSet::new();
        while let Some(fqn) = pending.pop() {
            if !seen.insert(fqn.clone()) || (owner.interface && fqn == "java.lang.Object") {
                continue;
            }
            if seen.len() > 96 {
                break;
            }
            self.budget.check()?;
            let Some(class) = generics::class_for_inheritance(&fqn, self.release) else {
                continue;
            };
            if let Some(method) = class
                .methods(&s.name)
                .find(|m| !m.is_static && inputs(&class, m).as_ref() == Some(&params))
            {
                let reference = format!("{}#{}({})", fqn, s.name, params.join(", "));
                let method_link = code_link(&s.name, &reference);
                let type_link = code_link(fqn.rsplit('.').next().unwrap_or(&fqn), &fqn);
                let kind = if class.interface {
                    "interface"
                } else {
                    "class"
                };
                let entry = format!("{method_link} in {kind} {type_link}");
                if method.is_abstract && !owner.interface {
                    specified.push(entry);
                } else {
                    overrides.push(entry);
                }
            } else {
                pending.extend(
                    class
                        .parents
                        .iter()
                        .rev()
                        .filter(|base| !class.interface || base.name != "java.lang.Object")
                        .map(|p| p.name.clone()),
                );
            }
        }
        let mut rows = vec![];
        for (title, entries) in [("Specified by", specified), ("Overrides", overrides)] {
            if !entries.is_empty() {
                rows.push((title, entries.join("\n")));
            }
        }
        Ok(rows)
    }
}
