//! PsiFormatUtil with the JavaDoc display options and the source types
//! used by JavaDocInfoGenerator. The resolver deliberately omits type
//! annotations, so render their positions from the same declaration tree.
use super::{Doc, NBSP};
use anyhow::{Result, ensure};
use rivo_syntax::{Annotation, Kind, Span, Symbol};
use tree_sitter::Node;

pub(super) enum AnnotationSite {
    All,
    Declaration,
    Type,
}

impl AnnotationSite {
    pub(super) fn shows(&self, type_use: bool) -> bool {
        match self {
            Self::All => true,
            Self::Declaration => !type_use,
            Self::Type => type_use,
        }
    }
}

pub(super) fn modifiers(symbol: &Symbol) -> String {
    [
        "public",
        "protected",
        "private",
        "static",
        "abstract",
        "sealed",
        "non-sealed",
        "final",
        "transient",
        "volatile",
    ]
    .into_iter()
    .filter(|flag| {
        symbol.has_flag(flag)
            && match *flag {
                "static" | "final" => symbol.kind != Kind::Enum,
                "abstract" => !matches!(symbol.kind, Kind::Interface | Kind::Annotation),
                _ => true,
            }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

fn meaningful(node: &Node<'_>) -> bool {
    !matches!(node.kind(), "line_comment" | "block_comment")
}

impl Doc<'_> {
    fn declaring_node(&self, at: Span) -> Result<Option<Node<'_>>> {
        let tree = self.declaration_tree()?;
        let mut node = tree
            .root_node()
            .named_descendant_for_byte_range(at.start as usize, at.end as usize);
        while let Some(current) = node {
            if let Some(name) = current.child_by_field_name("name")
                && name.byte_range() == at.range()
            {
                return Ok(Some(current));
            }
            node = current.parent();
        }
        Ok(None)
    }

    fn annotation_node(&self, node: Node<'_>) -> Option<Annotation> {
        if !matches!(node.kind(), "annotation" | "marker_annotation") {
            return None;
        }
        let name = node.child_by_field_name("name")?;
        let args = node
            .child_by_field_name("arguments")
            .map(|a| &self.text[a.byte_range()])
            .unwrap_or("");
        Some(Annotation {
            name: self.text[name.byte_range()].into(),
            args: args
                .strip_prefix('(')
                .and_then(|s| s.strip_suffix(')'))
                .unwrap_or(args)
                .to_owned(),
            at: Span {
                start: node.start_byte() as u32,
                end: node.end_byte() as u32,
                ..Default::default()
            },
        })
    }

    pub(super) fn declared_type(&self, at: Span, fallback: &str) -> Result<String> {
        if !self.text.contains('@') {
            return Ok(self.ty(fallback));
        }
        let Some(decl) = self.declaring_node(at)? else {
            return Ok(self.ty(fallback));
        };
        let Some(ty) = decl.child_by_field_name("type") else {
            return Ok(self.ty(fallback));
        };
        let mut result = String::new();
        // The grammar attaches annotations after method type parameters
        // directly to the method instead of the modifier list.
        if decl.kind() == "method_declaration" {
            let annotations = decl
                .named_children(&mut decl.walk())
                .take_while(|node| node.start_byte() < ty.start_byte())
                .filter_map(|node| self.annotation_node(node))
                .collect::<Vec<_>>();
            self.write_annotations(&mut result, &annotations, false);
        }
        let trailing = decl.child_by_field_name("dimensions");
        if !self.text[ty.byte_range()].contains('@')
            && trailing.is_none_or(|n| !self.text[n.byte_range()].contains('@'))
        {
            result.push_str(&self.ty(fallback));
        } else {
            let element = ty.child_by_field_name("element").unwrap_or(ty);
            result.push_str(&self.source_type(element, 0)?);
            for node in [trailing, ty.child_by_field_name("dimensions")]
                .into_iter()
                .flatten()
            {
                self.dimensions(node, &mut result);
            }
        }
        Ok(result)
    }

    fn dimensions(&self, node: Node<'_>, result: &mut String) {
        let mut group = Vec::new();
        for child in node.children(&mut node.walk()) {
            if child.kind() == "[" {
                let mut annotations = String::new();
                self.write_annotations(&mut annotations, &group, false);
                if !annotations.is_empty() {
                    result.push(NBSP);
                    result.push_str(&annotations);
                }
                group.clear();
                result.push_str("[]");
            } else if let Some(annotation) = self.annotation_node(child) {
                group.push(annotation);
            }
        }
    }

    fn source_type(&self, node: Node<'_>, depth: u8) -> Result<String> {
        ensure!(depth < 64, "Javadoc type nesting limit exceeded");
        let raw = &self.text[node.byte_range()];
        if !raw.contains('@') {
            return Ok(self.ty(raw));
        }
        let mut result = String::new();
        let nested = |n| self.source_type(n, depth + 1);
        let mut cursor = node.walk();
        let children = node.named_children(&mut cursor).filter(meaningful);
        match node.kind() {
            "array_type" => {
                if let Some(item) = node.child_by_field_name("element") {
                    result.push_str(&nested(item)?);
                }
                if let Some(dims) = node.child_by_field_name("dimensions") {
                    self.dimensions(dims, &mut result);
                }
            }
            "generic_type" => {
                for child in children {
                    if child.kind() == "type_arguments" {
                        result.push('<');
                        let params = child
                            .named_children(&mut child.walk())
                            .filter(meaningful)
                            .map(nested)
                            .collect::<Result<Vec<_>>>()?;
                        result.push_str(&params.join(", "));
                        result.push('>');
                    } else {
                        result.push_str(&nested(child)?);
                    }
                }
            }
            "annotated_type" | "wildcard" => {
                let mut annotations = Vec::new();
                let mut target = None;
                for child in children {
                    if let Some(attribute) = self.annotation_node(child) {
                        annotations.push(attribute);
                    } else if child.kind() != "super" {
                        target = Some(child);
                    }
                }
                self.write_annotations(&mut result, &annotations, false);
                if node.kind() == "wildcard" {
                    result.push('?');
                    if target.is_some() {
                        result.push_str(
                            if node.children(&mut node.walk()).any(|n| n.kind() == "super") {
                                " super "
                            } else {
                                " extends "
                            },
                        );
                    }
                }
                if let Some(target) = target {
                    result.push_str(&nested(target)?);
                }
            }
            "scoped_type_identifier" => {
                let mut annotations = Vec::new();
                let mut names = Vec::new();
                for child in children {
                    if let Some(attribute) = self.annotation_node(child) {
                        annotations.push(attribute);
                    } else {
                        names.push(&self.text[child.byte_range()]);
                    }
                }
                self.write_annotations(&mut result, &annotations, false);
                result.push_str(&self.ty(&names.join(".")));
            }
            _ => result = self.ty(raw),
        }
        Ok(result)
    }

    pub(super) fn explicit_permits(&self, symbol: &Symbol) -> Result<Vec<String>> {
        if !symbol.has_flag("sealed") && !self.text.contains("permits") {
            return Ok(Vec::new());
        }
        let Some(list) = self
            .declaring_node(symbol.at)?
            .and_then(|node| node.child_by_field_name("permits"))
            .and_then(|node| {
                node.named_children(&mut node.walk())
                    .find(|child| child.kind() == "type_list")
            })
        else {
            return Ok(Vec::new());
        };
        list.named_children(&mut list.walk())
            .filter(meaningful)
            .map(|ty| self.source_type(ty, 0))
            .collect()
    }

    pub(super) fn format_type_params(&self, symbol: &Symbol, in_link: bool) -> Result<String> {
        let unit = self.db.unit(self.id.file);
        let multi = symbol.type_params.len() > 1
            && symbol
                .type_params
                .iter()
                .all(|name| unit.first_bound(symbol, name).is_some());
        let params = if self.text.contains('@') {
            self.declaring_node(symbol.at)?
                .and_then(|decl| decl.child_by_field_name("type_parameters"))
        } else {
            None
        };
        let nodes = params
            .map(|params| {
                params
                    .named_children(&mut params.walk())
                    .filter(|n| n.kind() == "type_parameter")
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut parts = Vec::new();
        for (i, tp) in symbol.type_params.iter().enumerate() {
            let bounds = nodes.get(i).and_then(|p| {
                p.named_children(&mut p.walk())
                    .find(|n| n.kind() == "type_bound")
            });
            let bounds = if let Some(node) = bounds
                && self.text[node.byte_range()].contains('@')
            {
                node.named_children(&mut node.walk())
                    .filter(meaningful)
                    .map(|b| self.source_type(b, 0))
                    .collect::<Result<Vec<_>>>()?
            } else {
                unit.upper_bounds(symbol, tp)
                    .map(|b| self.ty(b))
                    .collect::<Vec<_>>()
            };
            parts.push(if bounds.is_empty() {
                tp.clone()
            } else {
                format!("{tp} extends {}", bounds.join(" & "))
            });
        }
        if multi {
            if in_link {
                Ok(format!("< {} >", parts.join(", ")))
            } else {
                let indent = " ".repeat(self.indent()?);
                Ok(format!(
                    "<\n{indent}{}\n>",
                    parts.join(&format!(", \n{indent}"))
                ))
            }
        } else {
            Ok(format!("<{}>", parts.join(", ")))
        }
    }
}
