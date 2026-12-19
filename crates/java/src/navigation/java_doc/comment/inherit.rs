//! JavaSuperTypeSearchUtil looks for each section independently. A selected
//! declaration can itself contain inheritDoc, which resumes the search
//! from that declaration. Only a missing description produces a copy row.
use super::{Comment, CopiedFrom, Doc, SymbolId, code_link};
use crate::{
    documentation::DeclarationComment,
    resolve::doc_parents::{Declaration, Hierarchy, Method},
};
use anyhow::{Context, Result, ensure};
use rivo_syntax::javadoc::{attached, inline_tags};
use std::cell::{Cell, OnceCell};

struct Entry {
    doc: Comment,
    parameters: Vec<String>,
    types: Vec<String>,
}

#[derive(Clone, Copy)]
enum Section<'a> {
    Description,
    Parameter(usize),
    TypeParameter(usize),
    Returns,
    Throws(&'a str),
}

impl Entry {
    fn part(&self, section: Section<'_>) -> Option<&str> {
        match section {
            Section::Description => (!self.doc.text.trim().is_empty()).then_some(&self.doc.text),
            Section::Parameter(i) => self
                .doc
                .params
                .get(self.parameters.get(i)?)
                .map(String::as_str),
            Section::TypeParameter(i) => self
                .doc
                .params
                .get(&format!("<{}>", self.types.get(i)?))
                .map(String::as_str),
            Section::Returns => self.doc.has_return_tag.then_some(&self.doc.returns),
            Section::Throws(name) => self
                .doc
                .throws
                .iter()
                .find(|(ex, _)| {
                    ex == name
                        || ((!name.contains('.') || !ex.contains('.'))
                            && ex.rsplit('.').next() == name.rsplit('.').next())
                })
                .map(|(_, text)| text.as_str()),
        }
    }
}

struct Search<'a, 'db> {
    d: &'a Doc<'db>,
    graph: Hierarchy,
    comments: Vec<OnceCell<Option<Entry>>>,
    remaining: Cell<usize>,
}

impl Search<'_, '_> {
    fn charge(&self, bytes: usize) -> Result<()> {
        self.remaining.set(
            self.remaining
                .get()
                .checked_sub(bytes)
                .context("Inherited Javadoc exceeds 1 MiB")?,
        );
        Ok(())
    }

    fn entry(&self, index: usize, method: &Method) -> Result<Option<&Entry>> {
        let entry = &self.comments[index];
        if entry.get().is_none() {
            let e = match &method.declaration {
                Declaration::Source(id) => self.d.source_comment(*id)?,
                Declaration::Binary(class, idx) => self
                    .d
                    .library
                    .comment(&self.graph.owners[index].name, Some(&class.methods[*idx]))?,
            };
            if let Some(item) = &e {
                self.charge(item.raw.len())?;
            }
            let _ = entry.set(e.map(|item| Entry {
                doc: Comment::parse(&item.raw, self.d.db.release(self.d.id.file)),
                parameters: item.parameters,
                types: item.type_parameters,
            }));
        }
        Ok(entry.get().and_then(Option::as_ref))
    }

    fn locate(
        &self,
        from: usize,
        section: Section<'_>,
        explicit: &str,
    ) -> Result<Option<(usize, &str)>> {
        self.d.budget.check()?;
        let mut seen = 1u128 << from;
        let mut stack = Vec::new();
        if let Some(object) = self.graph.object {
            stack.push(object);
        }
        let push_parents = |stack: &mut Vec<usize>, index: usize| {
            stack.extend(
                self.graph.owners[index]
                    .parents
                    .iter()
                    .rev()
                    .copied()
                    .filter(|p| Some(*p) != self.graph.object),
            );
        };
        push_parents(&mut stack, from);
        while let Some(i) = stack.pop() {
            if seen & (1 << i) != 0 {
                continue;
            }
            seen |= 1 << i;
            let owner = &self.graph.owners[i];
            if (explicit.is_empty()
                || owner.name == explicit
                || owner.name.rsplit('.').next() == Some(explicit))
                && let Some(method) = &owner.method
                && let Some(entry) = self.entry(i, method)?
                && let Some(value) = entry.part(section)
            {
                return Ok(Some((i, value)));
            }
            push_parents(&mut stack, i);
        }
        Ok(None)
    }

    fn expand(&self, from: usize, section: Section<'_>, raw: &str, active: u128) -> Result<String> {
        ensure!(
            active.count_ones() < 48,
            "Excessive nested Javadoc inheritance"
        );
        if active & (1 << from) != 0 {
            return Ok(String::new());
        }
        let mut value = String::new();
        let mut at = 0;
        for tag in inline_tags(raw).filter(|t| t.name == "inheritDoc") {
            self.charge(tag.start - at)?;
            value.push_str(&raw[at..tag.start]);
            if let Some((next, text)) = self.locate(from, section, tag.body.trim())? {
                value.push_str(&self.expand(next, section, text, active | (1 << from))?);
            }
            at = tag.end;
        }
        self.charge(raw.len() - at)?;
        value.push_str(&raw[at..]);
        Ok(value)
    }

    fn resolve(&self, section: Section<'_>, local: Option<&str>) -> Result<Option<String>> {
        if let Some(text) = local {
            return self.expand(0, section, text, 0).map(Some);
        }
        self.locate(0, section, "")?
            .map(|(index, value)| self.expand(index, section, value, 0))
            .transpose()
    }

    fn signatures(&self, doc: &mut Comment) {
        let caller = &self.graph.owners[0];
        let mut indices = self
            .graph
            .displayed(&self.d.resolver, self.d.db.release(self.d.id.file));
        indices.sort_by_key(|&i| self.graph.owners[i].name.rsplit('.').next());
        let method = &self.d.db.symbol(self.d.id).name;
        for i in indices {
            let owner = &self.graph.owners[i];
            let Some(member) = &owner.method else {
                continue;
            };
            let rows = if !caller.interface && member.is_abstract {
                &mut doc.bases
            } else if caller.interface == member.is_abstract {
                &mut doc.overrides
            } else {
                continue;
            };
            let target = match &member.declaration {
                Declaration::Source(id) => self.d.method_target(*id, &owner.name),
                Declaration::Binary(class, index) => class.methods[*index].target(&owner.name),
            };
            let kind = if owner.interface {
                "interface"
            } else {
                "class"
            };
            let simple = owner.name.rsplit('.').next().unwrap_or(&owner.name);
            rows.push(format!(
                "{} in {kind} {}",
                code_link(method, &target),
                code_link(simple, &owner.name)
            ));
        }
    }

    fn fill(&self, doc: &mut Comment) -> Result<()> {
        if !doc.text.trim().is_empty() {
            doc.text = self.expand(0, Section::Description, &doc.text, 0)?;
        } else if let Some((i, raw)) = self.locate(0, Section::Description, "")? {
            let owner = &self.graph.owners[i];
            let kind = if owner.interface {
                CopiedFrom::Interface
            } else {
                CopiedFrom::Class
            };
            doc.copied_from = Some((
                kind,
                self.d.short_name(&owner.name),
                owner.name.clone(),
                self.expand(i, Section::Description, raw, 0)?,
            ));
        }
        let symbol = self.d.db.symbol(self.d.id);
        for (i, p) in symbol.params.iter().enumerate() {
            if let Some(value) = self.resolve(
                Section::Parameter(i),
                doc.params.get(&p.name).map(String::as_str),
            )? {
                doc.params.insert(p.name.clone(), value);
            }
        }
        for (i, name) in symbol.type_params.iter().enumerate() {
            let key = format!("<{name}>");
            if let Some(value) = self.resolve(
                Section::TypeParameter(i),
                doc.params.get(&key).map(String::as_str),
            )? {
                doc.params.insert(key, value);
            }
        }
        if let Some(value) = self.resolve(
            Section::Returns,
            doc.has_return_tag.then_some(doc.returns.as_str()),
        )? {
            doc.has_return_tag = true;
            doc.returns = value;
        }
        for (name, value) in &mut doc.throws {
            *value = self.expand(0, Section::Throws(name), value, 0)?;
        }
        self.signatures(doc);
        Ok(())
    }
}

impl Doc<'_> {
    fn source_comment(&self, id: SymbolId) -> Result<Option<DeclarationComment>> {
        let d = self;
        let method = d.db.symbol(id);
        let source = d.db.unit(id.file);
        let owned;
        let text = if id.file == d.id.file {
            d.text
        } else {
            owned = d.db.files[id.file as usize].checked_text(d.project)?;
            &owned
        };
        Ok(attached(
            source,
            text,
            method.extent.start as usize,
            d.db.release(id.file),
        )
        .map(|raw| DeclarationComment {
            parameters: method.params.iter().map(|p| p.name.clone()).collect(),
            type_parameters: method.type_params.clone(),
            raw,
        }))
    }

    pub(super) fn inherited(&self, owner: SymbolId, doc: &mut Comment) -> Result<()> {
        let graph = self.resolver.documentation_hierarchy(
            self.id,
            owner,
            Some(self.library),
            self.budget,
        )?;
        let comments = (0..graph.owners.len()).map(|_| OnceCell::new()).collect();
        Search {
            d: self,
            graph,
            comments,
            remaining: Cell::new(1_048_576),
        }
        .fill(doc)
    }
}

/// A class tag locator checks each immediate super for an actual tag at
/// the same parameter position. It only climbs further on an explicit
/// inheritDoc inside that tag. Missing tags cannot skip a generation.
struct ClassTags<'a, 'db> {
    d: &'a Doc<'db>,
    owners_left: usize,
    bytes_left: usize,
}

impl Doc<'_> {
    pub(super) fn class_parameters(&self, doc: &mut Comment) -> Result<()> {
        ClassTags {
            d: self,
            owners_left: 128,
            bytes_left: 1_048_576,
        }
        .fill(
            doc,
            &self.db.symbol(self.id).type_params,
            Some(self.id),
            "",
            0,
        )
    }
}

impl ClassTags<'_, '_> {
    fn fill(
        &mut self,
        doc: &mut Comment,
        types: &[String],
        source: Option<SymbolId>,
        name: &str,
        depth: usize,
    ) -> Result<()> {
        let mut pending = types
            .iter()
            .enumerate()
            .filter_map(|(index, ty)| {
                let key = format!("<{ty}>");
                let value = doc.params.get(&key);
                (value.is_some_and(|s| inline_tags(s).any(|t| t.name == "inheritDoc"))
                    || depth == 0 && value.is_none())
                .then_some((index, key))
            })
            .collect::<Vec<_>>();
        if pending.is_empty() {
            return Ok(());
        }
        ensure!(depth < 48, "Excessive nested Javadoc inheritance");
        let d = self.d;
        let supers = if let Some(id) = source {
            d.resolver
                .direct_super_types(id)
                .into_iter()
                .filter_map(|(name, base)| {
                    let name = if base.is_some() {
                        name
                    } else {
                        d.library.qualify(d.db.unit(id.file), &name)?
                    };
                    Some((name, base))
                })
                .collect::<Vec<_>>()
        } else if let Some(class) = d.library.declaration(name)? {
            class
                .parents
                .iter()
                .map(|name| (name.clone(), None))
                .collect()
        } else {
            return Ok(());
        };
        for (name, base) in supers {
            if pending.is_empty() {
                break;
            }
            d.budget.check()?;
            self.owners_left = self
                .owners_left
                .checked_sub(1)
                .context("Javadoc supertype limit exceeded")?;
            let attached = match base {
                Some(id) => d.source_comment(id)?,
                None => d.library.comment(&name, None)?,
            };
            let Some(comment) = attached else {
                continue;
            };
            self.bytes_left = self
                .bytes_left
                .checked_sub(comment.raw.len())
                .context("Inherited Javadoc exceeds 1 MiB")?;
            let mut parent = Comment::parse(&comment.raw, d.db.release(d.id.file));
            self.fill(
                &mut parent,
                &comment.type_parameters,
                base,
                &name,
                depth + 1,
            )?;
            let mut remaining = Vec::new();
            for (index, key) in pending {
                let Some(text) = comment
                    .type_parameters
                    .get(index)
                    .and_then(|tp| parent.params.get(&format!("<{tp}>")))
                else {
                    remaining.push((index, key));
                    continue;
                };
                let mut merged = String::new();
                if let Some(local) = doc.params.get(&key) {
                    let mut start = 0;
                    for tag in inline_tags(local).filter(|t| t.name == "inheritDoc") {
                        self.bytes_left = self
                            .bytes_left
                            .checked_sub(text.len())
                            .context("Inherited Javadoc exceeds 1 MiB")?;
                        merged.push_str(&local[start..tag.start]);
                        merged.push_str(text);
                        start = tag.end;
                    }
                    merged.push_str(&local[start..]);
                } else {
                    merged.push_str(text);
                }
                doc.params.insert(key, merged);
            }
            pending = remaining;
        }
        Ok(())
    }
}
