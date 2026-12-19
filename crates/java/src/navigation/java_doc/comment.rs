//! Javadoc section parsing and inheritance by parameter slot. A method can
//! change parameter names while retaining its inherited contract.
mod sections;
mod inherit;
mod links;
mod markup;
use links::{format_link_tag, format_see_tag};
use super::{Doc, code_link};
use crate::SymbolId;
use anyhow::Result;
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
                    let (name, text) = tag
                        .body
                        .trim_start()
                        .split_once(char::is_whitespace)
                        .unwrap_or((body, ""));
                    doc.params
                        .entry(name.to_owned())
                        .or_insert_with(|| text.trim_start().to_owned());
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

impl Doc<'_> {
    pub(super) fn comment(&self) -> Result<Comment> {
        let s = self.db.symbol(self.id);
        let raw = rivo_syntax::javadoc::attached(
                self.db.unit(self.id.file),
                self.text,
                s.extent.start as usize,
                self.db.release(self.id.file),
        );
        let mut doc = Comment::parse(
            raw.as_deref().unwrap_or_default(),
            self.db.release(self.id.file)
        );
        // generateClassJavaDoc only opens sections for a local comment.
        if raw.is_some() && s.kind.is_type() && !s.type_params.is_empty() {
            self.class_parameters(&mut doc)?;
        }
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
        if let Some(owner) = self.db.owner_type(self.id) {
            self.inherited(owner, &mut doc)?;
        }
        if !has_local_desc
            && doc.copied_from.is_none()
            && let Some((name, target, value)) = self.getter_or_setter_field_doc()?
        {
            doc.copied_from = Some((CopiedFrom::Field, name, target, value));
        }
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
                    self.db.release(self.id.file)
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
