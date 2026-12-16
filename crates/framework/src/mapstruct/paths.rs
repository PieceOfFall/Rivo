use super::{
    properties::{Catalog, Via, source_type},
    rules::{Literal, attribute},
};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_java::{Definition, Resolver, Snapshot, SymbolId};
use std::ops::Range;

pub(super) struct Input<'a> {
    pub name: &'a str,
    pub class: Option<SymbolId>,
    pub param: Definition,
}
pub(super) struct Context<'a> {
    pub inputs: Vec<Input<'a>>,
    pub target: Option<SymbolId>,
    pub update: bool,
}

impl<'a> Context<'a> {
    pub fn new(r: &Resolver<'a>, method: SymbolId) -> Self {
        let u = r.db.unit(method.file);
        let s = r.db.symbol(method);
        let mut inputs = vec![];
        let mut target = source_type(r, method, &s.ty);
        let mut update = false;
        for (n, p) in s.params.iter().enumerate() {
            let annotations = u.parameter_annotations(p);
            let class = source_type(r, method, &p.ty);
            if attribute(u, annotations, "MappingTarget").is_some() {
                update = true;
                target = class;
            } else if !["Context", "TargetType"]
                .iter()
                .any(|name| attribute(u, annotations, name).is_some())
            {
                inputs.push(Input {
                    name: &p.name,
                    class,
                    param: Definition {
                        symbol: method,
                        parameter: Some(n as u32),
                    },
                });
            }
        }
        Self {
            inputs,
            target,
            update,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Step {
    pub definition: Definition,
    pub name: String,
    pub range: Option<Range<usize>>,
    via: Via,
}
impl Step {
    pub fn renamed(&self, db: &Snapshot, new: &str) -> Option<String> {
        self.via.property(db, self.definition.symbol, new)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Path {
    pub text: String,
    pub steps: Vec<Step>,
    pub resolved: bool,
}

impl Path {
    pub fn trace(
        r: &Resolver<'_>,
        index: &mut Catalog,
        ctx: &Context<'_>,
        literal: Literal<'_>,
        read: bool,
        budget: &Budget,
    ) -> Result<Self> {
        let mut path = Self {
            text: literal.text.to_owned(),
            steps: vec![],
            resolved: false,
        };
        let mut segments = literal.text.split('.').peekable();
        let Some(first) = segments.peek().copied() else {
            return Ok(path);
        };
        if first.is_empty() {
            return Ok(path);
        }
        let mut offset = 0;
        let range = |offset: usize, name: &str| {
            literal
                .start
                .map(|base| base + offset..base + offset + name.len())
        };
        let mut class = if !read {
            ctx.target
        } else if let Some(input) = ctx.inputs.iter().find(|param| param.name == first)
            && (literal.text.contains('.')
                || (literal.start.is_some() && ctx.inputs.len() > 1)
                || (literal.start.is_some()
                    && match input.class {
                        Some(id) => !index.list(r, id, true, budget)?.contains_key(first),
                        None => true,
                    }))
        {
            path.steps.push(Step {
                definition: input.param,
                name: first.to_owned(),
                range: range(0, first),
                via: Via::Parameter,
            });
            segments.next();
            offset += first.len() + 1;
            input.class
        } else {
            let mut candidates = vec![];
            for input in &ctx.inputs {
                if let Some(id) = input.class
                    && index.list(r, id, true, budget)?.contains_key(first)
                {
                    candidates.push(id);
                }
            }
            let [only] = candidates.as_slice() else {
                return Ok(path);
            };
            Some(*only)
        };
        while let Some(name) = segments.next() {
            ensure!(
                path.steps.len() < 64,
                "MapStruct property path exceeds 64 segments"
            );
            let Some(owner) = class else {
                return Ok(path);
            };
            // A nested target is traversed through its readable object until
            // the final setter or mutable field is selected.
            let getter = read || segments.peek().is_some();
            let Some(Some(property)) = index.list(r, owner, getter, budget)?.get(name) else {
                return Ok(path);
            };
            path.steps.push(Step {
                definition: property.id.into(),
                name: name.to_owned(),
                range: range(offset, name),
                via: property.via,
            });
            offset += name.len() + 1;
            class = property.next;
        }
        path.resolved = true;
        Ok(path)
    }
}
