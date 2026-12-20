//! JavaDocUtil selects a navigation element first. The text of a link
//! still comes from its original spelling, including parameter names.
mod relative;
pub(super) mod value;
use super::{Doc, SymbolId, code_link, markup};
use crate::resolve::doc_parameter;
use anyhow::Result;
use rivo_syntax::{Kind, javadoc::Link};
use std::collections::{HashSet, VecDeque};

enum Field {
    Source(SymbolId),
    Binary(Option<String>),
}

struct Target {
    href: String,
    class: bool,
    field: Option<Field>,
}

impl Target {
    fn class(href: String) -> Self {
        Self {
            href,
            class: true,
            field: None,
        }
    }
    fn method(href: String) -> Self {
        Self {
            href,
            class: false,
            field: None,
        }
    }
    fn field(owner: &str, name: &str, field: Field) -> Self {
        Self {
            href: format!("{owner}#{name}"),
            class: false,
            field: Some(field),
        }
    }
}

impl Doc<'_> {
    fn doc_package(&self, name: &str) -> Result<bool> {
        if name.is_empty() || name.ends_with('.') {
            return Ok(false);
        }
        if self.library.package(name) {
            return Ok(true);
        }
        // Package lookup includes subpackages of project source roots,
        // even for declarations outside this file's compile classpath.
        for (i, source) in self.db.files.iter().enumerate() {
            if i % 256 == 0 {
                self.budget.check()?;
            }
            if source
                .unit
                .package
                .strip_prefix(name)
                .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('.'))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn class_ref(&self, raw: &str) -> Option<String> {
        let raw = raw.rsplit_once('/').map_or(raw, |(_, name)| name);
        if self.is_type_param_in_scope(self.id, raw) {
            return Some(raw.to_owned());
        }
        self.target(self.id, raw)
    }

    fn class_label(&self, name: &str) -> String {
        self.class_ref(name)
            .map_or_else(|| name.to_owned(), |fqn| self.short_name(&fqn))
    }

    fn link_label(&self, link: Link<'_>, target: Option<&Target>) -> Result<String> {
        if let Some(label) = link.label {
            return markup::label(label);
        }
        let Some(target) = target else {
            return markup::label(&link.target.trim_start_matches('#').replace('#', "."));
        };
        let Some(name) = link.member else {
            return Ok(self.short_name(&target.href));
        };
        if target.class {
            return Ok(link.target.replace('#', "."));
        }
        let mut label = String::new();
        if !link.qualifier.is_empty() {
            let class = self.class_ref(link.qualifier);
            let mut scope = Some(self.id);
            while let Some(id) = scope {
                if self.db.symbol(id).kind.is_type() && Some(self.db.fqn(id)) == class {
                    break;
                }
                scope = self.db.owner_type(id);
            }
            if scope.is_none() {
                label.push_str(&self.class_label(link.qualifier));
                label.push('.');
            }
        }
        label.push_str(name);
        if let Some(params) = link.parameters {
            label.push('(');
            for (i, param) in params
                .split(',')
                .filter(|s| !s.trim().is_empty())
                .enumerate()
            {
                if i > 0 {
                    label.push_str(", ");
                }
                let param = param.trim();
                let at = param.find(['[', ' ']).unwrap_or(param.len());
                let class = &param[..at];
                // Only array brackets and spaces delimit the class name
                // for the label. An explicit ellipsis remains part of it.
                if class.ends_with("...") {
                    label.push_str(class);
                } else {
                    let base = class.split_once('<').map_or(class, |(base, _)| base);
                    label.push_str(&self.class_label(base));
                }
                label.push_str(&param[at..]);
            }
            label.push(')');
        }
        markup::label(&label)
    }

    fn find_doc_target(&self, link: Link<'_>) -> Result<Option<Target>> {
        self.budget.check()?;
        let qualifier = link
            .qualifier
            .rsplit_once('/')
            .map_or(link.qualifier, |(_, ty)| ty);
        let Some(name) = link.member else {
            if let Some(class) = self.class_ref(qualifier) {
                return Ok(Some(Target::class(class)));
            }
            return Ok(self
                .doc_package(qualifier)?
                .then(|| Target::class(qualifier.to_owned())));
        };
        let context = Some(self.id.local);
        let roots = if let Some(scope) = self.resolver.doc_class(self.id.file, context, qualifier) {
            let ids =
                self.resolver
                    .doc_members(self.id.file, context, scope, link, true, self.budget)?;
            if let Some(&id) = ids.first() {
                let symbol = self.db.symbol(id);
                if symbol.kind.is_type() {
                    return Ok((scope == id).then(|| Target::class(self.db.fqn(id))));
                }
                let Some(owner) = self.db.owner_type(id) else {
                    return Ok(None);
                };
                let class = self.db.fqn(owner);
                if symbol.kind.callable() {
                    return Ok(Some(Target::method(self.method_target(id, &class))));
                }
                return Ok(Some(Target::field(&class, &symbol.name, Field::Source(id))));
            }
            self.external_parent_fqns(scope)
        } else if let Some(fqn) = self.class_ref(qualifier) {
            vec![fqn]
        } else {
            return Ok(None);
        };
        self.binary_member(roots, name, link.parameters)
    }

    fn binary_member(
        &self,
        roots: Vec<String>,
        name: &str,
        parameters: Option<&str>,
    ) -> Result<Option<Target>> {
        let signature = parameters.map(|args| {
            args.split(',')
                .filter(|p| !p.trim().is_empty())
                .map(|p| self.qualified(self.id, doc_parameter(p).0))
                .collect::<Vec<_>>()
        });
        let mut todo = VecDeque::from(roots);
        let mut visited = HashSet::new();
        let mut method = None;
        while let Some(class) = todo.pop_front() {
            if !visited.insert(class.clone()) {
                continue;
            }
            if visited.len() > 64 {
                break;
            }
            let Some(decl) = self.library.declaration(&class)? else {
                continue;
            };
            if signature.is_none()
                && let Some(constant) = decl.fields.get(name)
            {
                return Ok(Some(Target::field(
                    &class,
                    name,
                    Field::Binary(constant.clone()),
                )));
            }
            if method.is_none() {
                for m in &decl.methods {
                    if m.name != name
                        || signature.as_ref().is_some_and(|args| m.parameters != *args)
                    {
                        continue;
                    }
                    let result = Target::method(m.target(&class));
                    if signature.is_some() {
                        return Ok(Some(result));
                    }
                    method = Some(result);
                    break;
                }
            }
            todo.extend(decl.parents.iter().cloned());
        }
        Ok(method)
    }
}

pub(super) fn format_link_tag(data: &str, plain: bool, d: &Doc<'_>) -> Result<String> {
    render_reference(data, plain, true, d)
}

fn render_reference(data: &str, plain: bool, inline: bool, d: &Doc<'_>) -> Result<String> {
    let Some(mut link) = Link::parse(data) else {
        return markup::label(data);
    };
    // A class reference with type arguments ends at its closing angle
    // bracket. The following fragment is a label, not a second reference.
    if let Some((class, _)) = link.qualifier.split_once('<') {
        let tail = data[link.class_holder().len()..].trim();
        link = Link {
            qualifier: class,
            target: class,
            member: None,
            parameters: None,
            label: (!tail.is_empty()).then_some(tail),
        };
    } else if link.member == Some("") && link.parameters.is_some() {
        // No name token followed '#'. Parentheses belong to the label.
        return markup::label(data.split_once('#').map_or(data, |(_, rest)| rest));
    } else if let Some(label) = link.interrupted_label(inline) {
        return markup::label(&label);
    }
    let target = d.find_doc_target(link)?;
    let label = d.link_label(link, target.as_ref())?;
    let Some(target) = target else {
        return Ok(label);
    };
    Ok(if plain {
        format!("[{label}](psi_element://{})", target.href)
    } else {
        code_link(&label, &target.href)
    })
}

pub(super) fn format_see_tag(data: &str, d: &Doc<'_>) -> Result<String> {
    if data.starts_with(['<', '"']) {
        markup::render(data, d)
    } else {
        render_reference(
            data,
            Link::parse(data).is_some_and(|link| link.label.is_some()),
            false,
            d,
        )
    }
}
