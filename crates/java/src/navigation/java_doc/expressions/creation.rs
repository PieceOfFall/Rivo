//! MutationSignature.fromCall's no-argument construction path. An anonymous
//! implementation of an interface constructs Object. A subclass may invoke
//! a protected constructor even if it is absent from the public method set.
use super::{Doc, literal_constraint, named_children_vec};
use crate::{ApiMethod, SymbolId};
use anyhow::Result;
use rivo_java_se::generics;
use rivo_syntax::{Kind, Lang};
use std::collections::HashSet;
use tree_sitter::{Node, Tree};

impl Doc<'_> {
    pub(super) fn pure_default_construction(
        &self,
        id: SymbolId,
        text: &str,
        tree: &Tree,
        expr: Node<'_>,
    ) -> Result<bool> {
        if expr.kind() != "object_creation_expression"
            || !expr
                .child_by_field_name("arguments")
                .is_some_and(|args| named_children_vec(args).is_empty())
        {
            return Ok(false);
        }
        let Some(raw) = expr.child_by_field_name("type") else {
            return Ok(false);
        };
        let name = self.resolver.java_type_text(id, &text[raw.byte_range()]);
        let mut owner = name
            .split_once('<')
            .map_or(name.as_str(), |(base, _)| base)
            .to_owned();
        let anonymous = named_children_vec(expr)
            .iter()
            .any(|n| n.kind() == "class_body");
        let mut seen = HashSet::new();
        let release = self.db.release(id.file);
        for _ in 0..32 {
            self.budget.check()?;
            match self.db.types_named(&owner) {
                [class] => {
                    let sym = self.db.symbol(*class);
                    if sym.kind == Kind::Interface && anonymous {
                        owner = "java.lang.Object".to_owned();
                        continue;
                    }
                    if sym.kind != Kind::Class
                        || !seen.insert(*class)
                        || !self.db.path(class.file).ends_with(".java")
                    {
                        return Ok(false);
                    }
                    let owned;
                    let (src, ast) = if class.file == id.file {
                        (text, tree)
                    } else {
                        let source =
                            self.db.files[class.file as usize].checked_text(self.project)?;
                        let parsed = rivo_syntax::syntax_tree(Lang::Java, &source, self.budget)?;
                        owned = (source, parsed);
                        (owned.0.as_str(), &owned.1)
                    };
                    let body = ast
                        .root_node()
                        .named_descendant_for_byte_range(sym.at.start as usize, sym.at.end as usize)
                        .and_then(|n| n.parent())
                        .and_then(|n| n.child_by_field_name("body"));
                    if !body.is_some_and(|body| default_initialization(src, body)) {
                        return Ok(false);
                    }
                    owner = "java.lang.Object".to_owned();
                    for (name, parent) in self.resolver.direct_super_types(*class) {
                        let interface = match parent {
                            Some(p) => self.db.symbol(p).kind == Kind::Interface,
                            None => generics::class_for_inheritance(&name, release)
                                .is_some_and(|p| p.interface),
                        };
                        if !interface {
                            owner = name;
                            break;
                        }
                    }
                }
                [] => {
                    let Some(class) = generics::class(&owner, release) else {
                        return Ok(false);
                    };
                    if class.interface && anonymous {
                        owner = "java.lang.Object".to_owned();
                        continue;
                    }
                    let inherited = anonymous || !seen.is_empty();
                    // The Java SE generic method table omits protected
                    // constructors. The attached SDK binary is definitive
                    // for an actual superclass edge and its exact descriptor.
                    if !inherited
                        && !class
                            .methods("<init>")
                            .any(|m| m.signature().is_some_and(|s| s.inputs.is_empty()))
                    {
                        return Ok(false);
                    }
                    return self.library.pure_platform_call(&ApiMethod {
                        owner,
                        name: "<init>".to_owned(),
                        params: vec![],
                        is_static: false,
                        varargs: false,
                    });
                }
                _ => return Ok(false),
            }
        }
        Ok(false)
    }
}

fn default_initialization(text: &str, body: Node<'_>) -> bool {
    if body.has_error() {
        return false;
    }
    for member in named_children_vec(body) {
        match member.kind() {
            "block" | "constructor_declaration" | "compact_constructor_declaration" => {
                return false;
            }
            "field_declaration" => {
                let children = named_children_vec(member);
                if children.iter().any(|n| {
                    n.kind() == "modifiers" && {
                        let mut cursor = n.walk();
                        n.children(&mut cursor).any(|m| m.kind() == "static")
                    }
                }) {
                    continue;
                }
                if children
                    .into_iter()
                    .filter(|n| n.kind() == "variable_declarator")
                    .filter_map(|n| n.child_by_field_name("value"))
                    .any(|v| literal_constraint(text, v).is_none())
                {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}
