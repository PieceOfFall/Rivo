//! Java declaration and documentation formatting for the IDEA wire view.
mod comment;
mod expressions;
mod types;

use crate::{Definition, Resolver, Snapshot, SymbolId};
use anyhow::{Result, ensure};
use rivo_core::{Budget, Project};
use rivo_syntax::{Kind, Lang, Unit};
use serde_json::{Value, json};
use std::collections::BTreeSet;

use crate::documentation::{NBSP, code_link, inferred};

struct Doc<'a> {
    db: &'a Snapshot,
    id: SymbolId,
    text: &'a str,
    resolver: Resolver<'a>,
    project: &'a Project,
    budget: &'a Budget,
    library: &'a dyn Fn(&Unit, &str) -> Option<String>,
}

impl Snapshot {
    pub fn java_info(
        &self,
        project: &Project,
        d: Definition,
        include_declaration: bool,
        budget: &Budget,
        library: &dyn Fn(&Unit, &str) -> Option<String>,
    ) -> Result<Value> {
        let source = &self.files[d.symbol.file as usize];
        let text = source.checked_text(project)?;
        let mut value = if include_declaration {
            self.symbol_info_from(&text, d, 1)?
        } else {
            json!({})
        };
        if source.unit.lang != Lang::Java {
            if !include_declaration {
                value["documentation"] =
                    self.symbol_info_from(&text, d, 1)?["documentation"].take();
            }
            return Ok(value);
        }
        let doc = Doc {
            db: self,
            id: d.symbol,
            text: &text,
            resolver: Resolver::new(self),
            project,
            budget,
            library,
        };
        let markdown = doc.render(d.parameter)?;
        ensure!(markdown.len() <= 1_048_576, "Documentation exceeds 1 MiB");
        value["documentation"] = markdown.into();
        Ok(value)
    }

    pub fn package_info(
        &self,
        project: &Project,
        path: &str,
        line: usize,
        column: usize,
        budget: &Budget,
    ) -> Result<Option<Value>> {
        let Ok(file) = self.file(path) else {
            return Ok(None);
        };
        let package = &self.unit(file).package;
        if package.is_empty() {
            return Ok(None);
        }
        let source = self.files[file as usize].checked_text(project)?;
        let Some(raw) = source.lines().nth(line.saturating_sub(1)) else {
            return Ok(None);
        };
        let Some(tail) = raw
            .trim_start()
            .strip_prefix("package")
            .filter(|s| s.starts_with(char::is_whitespace))
            .map(str::trim_start)
            .filter(|s| s.starts_with(package))
        else {
            return Ok(None);
        };
        let start = raw.len() - tail.len();
        let first = raw[..start].encode_utf16().count() + 1;
        if !(first..=first + package.encode_utf16().count()).contains(&column) {
            return Ok(None);
        }
        let mut classes = BTreeSet::new();
        for file in &self.files {
            budget.check()?;
            if &file.unit.package != package {
                continue;
            }
            for ty in file
                .unit
                .symbols
                .iter()
                .filter(|item| item.kind.is_type() && item.owner.is_none())
            {
                classes.insert(ty.name.as_str());
                ensure!(classes.len() <= 4096, "Package has too many classes");
            }
        }
        let mut text = format!("\u{60}{package}\u{60}\n### Package classes:");
        for name in classes {
            text.push_str(&format!(
                "\n{NBSP}{}",
                code_link(name, &format!("{package}.{name}"))
            ));
            ensure!(text.len() <= 1_048_576, "Documentation exceeds 1 MiB");
        }
        Ok(Some(json!({"documentation":text})))
    }
}

impl Doc<'_> {
    fn render(&self, parameter: Option<u32>) -> Result<String> {
        let symbol = self.db.symbol(self.id);
        let comment = self.comment()?;
        if let Some(n) = parameter {
            let p = &symbol.params[n as usize];
            let mut text = format!("{} {}", self.ty(&p.ty), p.name);
            if let Some(section) = comment.parameter(&p.name) {
                text.push('\n');
                text.push_str(&section);
            }
            return Ok(text);
        }
        let mut text = String::new();
        if symbol.kind != Kind::Local {
            let name = if let Some(owner) = self.db.owner_type(self.id) {
                self.db.fqn(owner)
            } else {
                self.db.unit(self.id.file).package.clone()
            };
            if !name.is_empty() {
                text.push_str(&code_link(&name, &name));
                text.push('\n');
            }
        }
        let flags = symbol.flags.join(" ");
        if symbol.kind.is_type() {
            if !flags.is_empty() {
                text.push_str(&flags);
                text.push(' ');
            }
            let kind = match symbol.kind {
                Kind::Interface => "interface",
                Kind::Enum => "enum",
                Kind::Record => "record",
                Kind::Annotation => "@interface",
                _ => "class",
            };
            text.push_str(&format!("{kind} {}", symbol.name));
            if !symbol.type_params.is_empty() {
                text.push_str(&format!("<{}>", symbol.type_params.join(", ")));
            }
            let mut extends = vec![];
            let mut implements = vec![];
            for parent in &symbol.parents {
                let fqn = self.resolver.type_name(self.id, parent);
                let is_interface = self
                    .db
                    .types_named(&fqn)
                    .iter()
                    .any(|&id| self.db.symbol(id).kind == Kind::Interface);
                let head = &self.text[symbol.at.end as usize..symbol.extent.end as usize];
                let declared = head.split('{').next().unwrap_or_default();
                if symbol.kind != Kind::Interface
                    && (is_interface
                        || declared
                            .split_once("implements")
                            .is_some_and(|(_, rest)| rest.contains(parent)))
                {
                    implements.push(self.ty(parent));
                } else {
                    extends.push(self.ty(parent));
                }
            }
            for (name, parents) in [("extends", extends), ("implements", implements)] {
                if !parents.is_empty() {
                    text.push_str(&format!("\n{name} {}", parents.join(", ")));
                }
            }
        } else if symbol.kind.callable() {
            let required = self.non_null_parameter()?;
            if required.is_some() {
                text.push_str(&format!("{}{NBSP}\n", inferred("NotNull")));
            }
            if !flags.is_empty() {
                text.push_str(&flags);
                text.push(NBSP);
            }
            if !symbol.ty.is_empty() {
                text.push_str(&self.ty(&symbol.ty));
                text.push(NBSP);
            }
            text.push_str(&symbol.name);
            text.push('(');
            for (n, p) in symbol.params.iter().enumerate() {
                if n > 0 {
                    text.push(',');
                }
                text.push_str("\n    ");
                if required == Some(n) {
                    text.push_str(&inferred("NotNull"));
                    text.push(NBSP);
                }
                text.push_str(&self.ty(&p.ty));
                text.push(NBSP);
                text.push_str(&p.name);
            }
            if !symbol.params.is_empty() {
                text.push('\n');
            }
            text.push(')');
        } else {
            if !flags.is_empty() {
                text.push_str(&flags);
                text.push(' ');
            }
            if !symbol.ty.is_empty() {
                text.push_str(&self.ty(&symbol.ty));
                text.push(' ');
            }
            text.push_str(&symbol.name);
            if let Some(init) = self.initializer()? {
                text.push_str(" = ");
                text.push_str(&init);
            }
        }
        text.push_str(&comment.render(self));
        Ok(text)
    }
}
