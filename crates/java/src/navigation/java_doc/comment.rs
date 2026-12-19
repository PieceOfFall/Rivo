//! Javadoc section parsing and inheritance by parameter slot. A method can
//! change parameter names while retaining its inherited contract.
mod links;
mod markup;
use links::{format_link_tag, format_see_tag};
mod sections;
use super::{Doc, code_link};
use crate::SymbolId;
use anyhow::{Context, Result};
use rivo_syntax::Kind;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
enum CopiedFrom {
    Interface,
    Class,
    Field,
}

#[derive(Default)]
pub(super) struct Comment {
    pub text: String,
    copied_from: Option<(CopiedFrom, String, String, String)>,
    params: BTreeMap<String, String>,
    returns: String,
    has_return_tag: bool,
    throws: Vec<(String, String)>,
    authors: Vec<String>,
    since: Vec<String>,
    version: Option<String>,
    deprecated: Option<String>,
    see: Vec<String>,
    other: Vec<(String, String)>,
    bases: Vec<String>,
    overrides: Vec<String>,
}

impl Comment {
    pub fn parse(raw: &str, release: Option<u16>) -> Self {
        use rivo_syntax::javadoc::{block_tags, inline_tags};
        let mut tags = block_tags(raw).peekable();
        let mut doc = Self {
            text: raw[..tags.peek().map_or(raw.len(), |t| t.start)]
                .trim_start()
                .to_owned(),
            ..Self::default()
        };
        for tag in tags {
            let body = tag.body.trim();
            match tag.name {
                "param" => {
                    let (name, text) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
                    doc.params
                        .entry(name.to_owned())
                        .or_insert_with(|| text.trim().to_owned());
                }
                "return" => {
                    if !doc.has_return_tag {
                        doc.has_return_tag = true;
                        doc.returns = body.to_owned();
                    }
                }
                "throws" | "exception" => {
                    let (ex, desc) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
                    doc.throws.push((ex.to_owned(), desc.trim().to_owned()));
                }
                "author" => doc.authors.push(body.to_owned()),
                "since" => doc.since.push(body.to_owned()),
                "version" => {
                    doc.version.get_or_insert_with(|| body.to_owned());
                }
                "deprecated" => {
                    doc.deprecated.get_or_insert_with(|| body.to_owned());
                }
                "see" => doc.see.push(body.to_owned()),
                name => doc.other.push((name.to_owned(), body.to_owned())),
            }
        }
        // ReturnTagLocator tries the first block tag even when an inline
        // tag appears earlier. Only Java 16+ uses the latter as a fallback.
        if !doc.has_return_tag
            && release.is_none_or(|level| level >= 16)
            && let Some(tag) = inline_tags(&doc.text).find(|tag| tag.name == "return")
        {
            doc.has_return_tag = true;
            doc.returns = tag.body.trim().to_owned();
        }
        doc
    }
}

fn fill(local: &mut String, parent: &str, remaining: &mut usize) -> Result<()> {
    let empty = local.trim().is_empty();
    let copies = if empty {
        1
    } else {
        local.matches("{@inheritDoc}").count()
    };
    *remaining = remaining
        .checked_sub(copies.saturating_mul(parent.len()))
        .context("Inherited Javadoc exceeds 1 MiB")?;
    if empty {
        *local = parent.to_owned();
    } else if copies > 0 {
        *local = local.replace("{@inheritDoc}", parent);
    }
    Ok(())
}

impl Doc<'_> {
    pub(super) fn comment(&self) -> Result<Comment> {
        let s = self.db.symbol(self.id);
        let mut doc = Comment::parse(
            &rivo_syntax::javadoc::attached(
                self.db.unit(self.id.file),
                self.text,
                s.extent.start as usize,
                self.db.release(self.id.file),
            )
            .unwrap_or_default(),
            self.db.release(self.id.file),
        );
        if s.kind != Kind::Method {
            return Ok(doc);
        }
        let has_local_desc = !doc.text.trim().is_empty();
        if s.has_flag("private") || s.has_flag("static") {
            if !has_local_desc
                && let Some((field_name, field_target, field_doc)) =
                    self.getter_or_setter_field_doc()?
            {
                doc.copied_from = Some((CopiedFrom::Field, field_name, field_target, field_doc));
            }
            return Ok(doc);
        }
        let owner_is_interface = self
            .db
            .owner_type(self.id)
            .is_some_and(|owner| self.db.symbol(owner).kind == Kind::Interface);
        let mut remaining: usize = 1_048_576;
        let mut seen_owners = BTreeSet::new();
        let mut base_entries: Vec<(String, String)> = Vec::new();
        let mut override_entries: Vec<(String, String)> = Vec::new();
        for (i, &id) in self.db.named(&s.name).iter().enumerate() {
            if i % 64 == 0 {
                self.budget.check()?;
            }
            if base_entries.len() + override_entries.len() >= 32 {
                break;
            }
            if !self.resolver.overrides(self.id, id) {
                continue;
            }
            let Some(owner) = self.db.owner_type(id) else {
                continue;
            };
            let origin = self.db.symbol(id);
            let parent = self.db.symbol(owner);
            let class = self.db.fqn(owner);
            seen_owners.insert(class.clone());
            let file = &self.db.files[id.file as usize];
            let src = file.checked_text(self.project)?;
            let comment = Comment::parse(
                &rivo_syntax::javadoc::attached(
                    &file.unit,
                    &src,
                    origin.extent.start as usize,
                    self.db.release(id.file),
                )
                .unwrap_or_default(),
                self.db.release(id.file),
            );
            if !has_local_desc && doc.copied_from.is_none() && !comment.text.trim().is_empty() {
                remaining = remaining
                    .checked_sub(comment.text.len())
                    .context("Inherited Javadoc exceeds 1 MiB")?;
                doc.copied_from = Some((
                    if parent.kind == Kind::Interface {
                        CopiedFrom::Interface
                    } else {
                        CopiedFrom::Class
                    },
                    parent.name.clone(),
                    class.clone(),
                    comment.text.clone(),
                ));
            } else if has_local_desc {
                fill(&mut doc.text, &comment.text, &mut remaining)?;
            }
            fill(&mut doc.returns, &comment.returns, &mut remaining)?;
            for (p, original) in s.params.iter().zip(&origin.params) {
                if let Some(inherited) = comment.params.get(&original.name) {
                    fill(
                        doc.params.entry(p.name.clone()).or_default(),
                        inherited,
                        &mut remaining,
                    )?;
                }
            }
            for (tp, original_tp) in s.type_params.iter().zip(&origin.type_params) {
                let src_key = format!("<{original_tp}>");
                if let Some(inherited) = comment.params.get(&src_key) {
                    let dst_key = format!("<{tp}>");
                    fill(
                        doc.params.entry(dst_key).or_default(),
                        inherited,
                        &mut remaining,
                    )?;
                }
            }
            let is_abstract = parent.kind == Kind::Interface || origin.has_flag("abstract");
            let kind = if parent.kind == Kind::Interface {
                "interface"
            } else {
                "class"
            };
            let target = self.method_target(id, &class);
            let entry = format!(
                "{} in {kind} {}",
                code_link(&s.name, &target),
                code_link(&parent.name, &class)
            );
            if is_abstract && !owner_is_interface {
                base_entries.push((parent.name.clone(), entry));
            } else if owner_is_interface == is_abstract {
                override_entries.push((parent.name.clone(), entry));
            }
        }
        // Also search external library / SDK super-types (`Specified by:` / `Overrides:` /
        // inherited Javadoc from JDK `src.zip` or library source attachments).
        if base_entries.len() + override_entries.len() < 32
            && let Some(owner) = self.db.owner_type(self.id)
        {
            let external_parents = self.external_parent_fqns(owner);
            if !external_parents.is_empty() {
                for ext in (self.external_supers)(&external_parents, &s.name, s.params.len()) {
                    if base_entries.len() + override_entries.len() >= 32 {
                        break;
                    }
                    if !seen_owners.insert(ext.owner_fqn.clone()) {
                        continue;
                    }
                    // Only fall back to implicit `java.lang.Object` when no closer concrete
                    // superclass already overrides the method.
                    if ext.owner_fqn == "java.lang.Object" && !override_entries.is_empty() {
                        continue;
                    }
                    if let Some(raw_doc) = &ext.raw_doc {
                        let comment = Comment::parse(raw_doc, self.db.release(self.id.file));
                        if !has_local_desc
                            && doc.copied_from.is_none()
                            && !comment.text.trim().is_empty()
                        {
                            remaining = remaining
                                .checked_sub(comment.text.len())
                                .context("Inherited Javadoc exceeds 1 MiB")?;
                            doc.copied_from = Some((
                                if ext.owner_is_interface {
                                    CopiedFrom::Interface
                                } else {
                                    CopiedFrom::Class
                                },
                                ext.owner_simple.clone(),
                                ext.owner_fqn.clone(),
                                comment.text.clone(),
                            ));
                        } else if has_local_desc {
                            fill(&mut doc.text, &comment.text, &mut remaining)?;
                        }
                        fill(&mut doc.returns, &comment.returns, &mut remaining)?;
                        for (p, original_name) in s.params.iter().zip(&ext.param_names) {
                            if let Some(inherited) = comment.params.get(original_name) {
                                fill(
                                    doc.params.entry(p.name.clone()).or_default(),
                                    inherited,
                                    &mut remaining,
                                )?;
                            }
                        }
                    }
                    let is_abstract = ext.method_is_abstract;
                    let kind = if ext.owner_is_interface {
                        "interface"
                    } else {
                        "class"
                    };
                    let target = format!(
                        "{}#{}({})",
                        ext.owner_fqn,
                        s.name,
                        ext.param_types.join(", ")
                    );
                    let entry = format!(
                        "{} in {kind} {}",
                        code_link(&s.name, &target),
                        code_link(&ext.owner_simple, &ext.owner_fqn)
                    );
                    if is_abstract && !owner_is_interface {
                        base_entries.push((ext.owner_simple, entry));
                    } else if owner_is_interface == is_abstract {
                        override_entries.push((ext.owner_simple, entry));
                    }
                }
            }
        }
        // Mirrors `JavaDocInfoGenerator.generateDocInfoCore`: if a getter/setter has no own
        // description and no inherited super-method description, copy Javadoc from its backing field.
        if !has_local_desc
            && doc.copied_from.is_none()
            && let Some((field_name, field_target, field_doc)) =
                self.getter_or_setter_field_doc()?
        {
            doc.copied_from = Some((CopiedFrom::Field, field_name, field_target, field_doc));
        }
        base_entries.sort_by(|a, b| a.0.cmp(&b.0));
        override_entries.sort_by(|a, b| a.0.cmp(&b.0));
        doc.bases = base_entries.into_iter().map(|(_, e)| e).collect();
        doc.overrides = override_entries.into_iter().map(|(_, e)| e).collect();
        Ok(doc)
    }

    fn getter_or_setter_field_doc(&self) -> Result<Option<(String, String, String)>> {
        let s = self.db.symbol(self.id);
        if s.kind != Kind::Method || s.has_flag("abstract") || s.has_flag("native") {
            return Ok(None);
        }
        let Some(owner) = self.db.owner_type(self.id) else {
            return Ok(None);
        };
        let tree = self.declaration_tree()?;
        let Some(body) = tree
            .root_node()
            .named_descendant_for_byte_range(s.at.start as usize, s.at.end as usize)
            .and_then(|n| n.parent())
            .and_then(|n| n.child_by_field_name("body"))
        else {
            return Ok(None);
        };
        let mut stmts = Vec::new();
        let mut cursor = body.walk();
        for ch in body.named_children(&mut cursor) {
            if !matches!(ch.kind(), "line_comment" | "block_comment") {
                stmts.push(ch);
            }
        }
        if stmts.len() != 1 {
            return Ok(None);
        }
        let stmt = stmts[0];
        let field_name = if s.params.is_empty() && stmt.kind() == "return_statement" {
            stmt.named_child(0)
                .and_then(|e| simple_field_name(e, self.text))
        } else if s.params.len() == 1 && stmt.kind() == "expression_statement" {
            stmt.named_child(0)
                .filter(|e| e.kind() == "assignment_expression")
                .and_then(|a| {
                    let rhs = a.child_by_field_name("right")?;
                    if rhs.kind() == "identifier"
                        && &self.text[rhs.byte_range()] == s.params[0].name.as_str()
                    {
                        a.child_by_field_name("left")
                            .and_then(|l| simple_field_name(l, self.text))
                    } else {
                        None
                    }
                })
        } else {
            None
        };
        let Some(field_name) = field_name else {
            return Ok(None);
        };
        let unit = self.db.unit(self.id.file);
        for (idx, sym) in unit.symbols.iter().enumerate() {
            if matches!(sym.kind, Kind::Field | Kind::Constant)
                && sym.owner == Some(owner.local)
                && sym.name == field_name
            {
                let field_id = SymbolId {
                    file: self.id.file,
                    local: idx as u32,
                };
                if let Some(raw) = rivo_syntax::javadoc::attached(
                    unit,
                    self.text,
                    sym.extent.start as usize,
                    self.db.release(self.id.file),
                ) {
                    let parsed = Comment::parse(&raw, self.db.release(self.id.file));
                    if !parsed.text.trim().is_empty() {
                        let owner_fqn = self.db.fqn(owner);
                        let target = format!("{owner_fqn}#{}", self.db.symbol(field_id).name);
                        return Ok(Some((field_name.to_owned(), target, parsed.text)));
                    }
                }
                break;
            }
        }
        Ok(None)
    }

    /// Collect resolved FQNs of external (non-workspace) supertypes reachable from `owner`.
    fn external_parent_fqns(&self, owner: SymbolId) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen_ws = BTreeSet::new();
        let mut seen_ext = BTreeSet::new();
        let mut stack = vec![owner];
        while let Some(ty_id) = stack.pop() {
            if !seen_ws.insert(ty_id) || seen_ws.len() > 64 {
                continue;
            }
            for parent in &self.db.symbol(ty_id).parents {
                let raw = parent.split('<').next().unwrap_or(parent).trim();
                let Some(fqn) = self.target(ty_id, raw) else {
                    continue;
                };
                let ws_matches = self.db.types_named(&fqn);
                if ws_matches.is_empty() {
                    if seen_ext.insert(fqn.clone()) {
                        out.push(fqn);
                    }
                } else {
                    for &next in ws_matches {
                        stack.push(next);
                    }
                }
            }
        }
        // Implicit `java.lang.Object` superclass for non-interface types.
        if self.db.symbol(owner).kind != Kind::Interface
            && seen_ext.insert("java.lang.Object".to_owned())
        {
            out.push("java.lang.Object".to_owned());
        }
        out
    }

    fn method_target(&self, id: SymbolId, class: &str) -> String {
        let symbol = self.db.symbol(id);
        let types = self
            .resolver
            .erased_parameters(id)
            .iter()
            .zip(&symbol.params)
            .map(|(erased, p)| {
                let base = erased.trim_end_matches("[]");
                let name = self.target(id, base).unwrap_or_else(|| base.to_owned());
                let suffix = &erased[base.len()..];
                if let Some(raw) = p.ty.strip_suffix("...")
                    && !raw.contains('<')
                    && !self.is_type_param_in_scope(id, raw.trim_end_matches("[]"))
                {
                    return format!("{name}{}...", suffix.strip_suffix("[]").unwrap_or(suffix));
                }
                format!("{name}{suffix}")
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!("{class}#{}({types})", symbol.name)
    }
}

fn simple_field_name<'a>(mut expr: tree_sitter::Node<'a>, text: &'a str) -> Option<&'a str> {
    while expr.kind() == "parenthesized_expression" {
        expr = expr.named_child(0)?;
    }
    match expr.kind() {
        "identifier" => Some(&text[expr.byte_range()]),
        "field_access" => {
            if expr
                .child_by_field_name("object")
                .is_some_and(|o| o.kind() == "this")
            {
                expr.child_by_field_name("field")
                    .map(|f| &text[f.byte_range()])
            } else {
                None
            }
        }
        _ => None,
    }
}
