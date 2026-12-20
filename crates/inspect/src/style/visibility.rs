//! ClassEscapesItsScopeInspection visits Java references in signatures.
//! Module API and ordinary Java visibility are separate, ordered checks.
use crate::{Collector, Severity, suppression};
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::{JavaModule, Kind};
use std::borrow::Cow;
use tree_sitter::Node;

pub(super) const RULE: &str = "ClassEscapesItsScope";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Visibility {
    Private,
    PackageLocal,
    Protected,
    Public,
}

fn visibility(r: &Resolver<'_>, id: SymbolId) -> Visibility {
    let s = r.db.symbol(id);
    if s.has_flag("private") {
        return Visibility::Private;
    }
    if let Some(parent) = r.db.owner_type(id) {
        match r.db.symbol(parent).kind {
            Kind::Interface | Kind::Annotation => return Visibility::Public,
            Kind::Enum if s.kind == Kind::Constructor => return Visibility::Private,
            _ => {}
        }
    }
    if s.has_flag("public") {
        Visibility::Public
    } else if s.has_flag("protected") {
        Visibility::Protected
    } else {
        Visibility::PackageLocal
    }
}

fn final_class(r: &Resolver<'_>, id: SymbolId) -> bool {
    let s = r.db.symbol(id);
    match s.kind {
        Kind::Record => true,
        // An enum with a constant-specific class body is implicitly sealed.
        Kind::Enum => {
            let unit = r.db.unit(id.file);
            let name = unit.fqn(id.local as usize);
            !unit.symbols.iter().any(|child| {
                child.is_anonymous()
                    && child.parents.first() == Some(&name)
                    && child.owner.is_some_and(|i| {
                        let constant = &unit.symbols[i as usize];
                        constant.kind == Kind::Constant && constant.owner == Some(id.local)
                    })
            })
        }
        _ => s.has_flag("final") || (s.has_flag("value") && !s.has_flag("abstract")),
    }
}

fn module_api(r: &Resolver<'_>, mut id: SymbolId, module: &JavaModule) -> bool {
    let unit = r.db.unit(id.file);
    loop {
        let parent = r.db.owner_type(id);
        match visibility(r, id) {
            Visibility::Public => {}
            Visibility::Protected if !parent.is_some_and(|p| final_class(r, p)) => {}
            _ => return false,
        }
        let Some(parent) = parent else {
            return module.exports.contains(&unit.package);
        };
        id = parent;
    }
}

pub(super) struct Inspection {
    file: u32,
    descriptor: Option<u32>,
}

impl Inspection {
    pub(super) fn new(
        report: &Collector<'_>,
        r: &Resolver<'_>,
        cp: &CheckClasspath,
        file: u32,
        level: Option<u16>,
    ) -> Self {
        let descriptor = if report.profile.visibility.module_api && level.is_none_or(|v| v >= 9) {
            cp.module_descriptor(r.db, file).filter(|&f| {
                r.db.unit(f)
                    .module
                    .as_ref()
                    .is_some_and(|m| m.exports.contains(&r.db.unit(file).package))
            })
        } else {
            None
        };
        Self { file, descriptor }
    }

    pub(super) fn member(
        &self,
        report: &mut Collector<'_>,
        r: &Resolver<'_>,
        cp: &CheckClasspath,
        node: Node<'_>,
        text: &str,
    ) -> Result<()> {
        let Some(id) = declaration(r, self.file, node, text) else {
            return Ok(());
        };
        let Some(owner) = r.db.owner_type(id) else {
            return Ok(());
        };
        // Private ancestors disqualify the member. Local and anonymous
        // containers have no qualified name and cannot form a module API.
        let mut parent = Some(owner);
        while let Some(p) = parent {
            if r.db.unit(self.file).is_local_type(p.local)
                || visibility(r, p) == Visibility::Private
            {
                return Ok(());
            }
            parent = r.db.owner_type(p);
        }
        let options = &report.profile.visibility;
        let scope = visibility(r, id);
        let ordinary = match scope {
            Visibility::Public | Visibility::Protected => options.public_api,
            Visibility::PackageLocal => options.package_local,
            Visibility::Private => return Ok(()),
        };
        let module = self
            .descriptor
            .and_then(|f| r.db.unit(f).module.as_deref())
            .filter(|m| module_api(r, id, m));
        if !ordinary && module.is_none() {
            return Ok(());
        }
        // Only the declaring class and member are compared with the
        // target's own modifier. Grandparents do not lower these ranks.
        let limit = scope.min(visibility(r, owner));
        let mut stack = vec![node];
        let mut steps = 0usize;
        while let Some(current) = stack.pop() {
            steps += 1;
            if steps.is_multiple_of(128) {
                report.budget.check()?;
            }
            let parent_kind = current.kind();
            for child in current.named_children(&mut current.walk()) {
                match child.kind() {
                    "type_identifier" | "generic_type" | "scoped_type_identifier" => {
                        if child.kind() != "type_identifier" {
                            stack.push(child);
                        }
                        if matches!(
                            parent_kind,
                            "generic_type" | "scoped_type_identifier" | "type_parameter"
                        ) {
                            continue;
                        }
                    }
                    "formal_parameters" | "formal_parameter" | "spread_parameter"
                    | "type_arguments" | "wildcard" | "annotated_type" | "array_type"
                    | "type_parameters" | "type_parameter" | "type_bound" | "throws" => {
                        stack.push(child);
                        continue;
                    }
                    _ => continue,
                }
                let name = class_name(child, text);
                let Some(target) = r.referenced_class(self.file, Some(id.local), &name) else {
                    continue;
                };
                let issue = if let Some(m) = module
                    && !module_api(r, target, m)
                    && cp.in_module_source(r.db, self.file, target.file)
                {
                    format!("is not exported from module '{}'", m.name)
                } else if ordinary && limit > visibility(r, target) {
                    "is exposed outside its defined visibility scope".to_owned()
                } else {
                    continue;
                };
                if !suppression::java(node, text, child.start_byte(), RULE) {
                    let reference = highlighted(&text[child.byte_range()]);
                    report.add_through(
                        report.lines.position(child.start_byte())?,
                        report.lines.position(child.end_byte())?,
                        Severity::Warning,
                        Some(RULE),
                        format!("Class '{reference}' {issue}"),
                    );
                }
            }
        }
        Ok(())
    }
}

fn declaration(r: &Resolver<'_>, file: u32, node: Node<'_>, text: &str) -> Option<SymbolId> {
    let name = node
        .child_by_field_name("declarator")
        .unwrap_or(node)
        .child_by_field_name("name")?;
    let named = r.db.named(&text[name.byte_range()]);
    named[named.partition_point(|id| id.file < file)..]
        .iter()
        .copied()
        .take_while(|id| id.file == file)
        .find(|&id| r.db.symbol(id).at.start as usize == name.start_byte())
}

// Only the reference name participates in class resolution. Type arguments
// have their own reference nodes. They remain in the highlighted text.
fn class_name<'a>(node: Node<'_>, text: &'a str) -> Cow<'a, str> {
    if node.kind() == "type_identifier" {
        return Cow::Borrowed(&text[node.byte_range()]);
    }
    let mut name = String::new();
    let mut cursor = node.walk();
    loop {
        let token = cursor.node();
        match token.kind() {
            "generic_type" | "scoped_type_identifier" if cursor.goto_first_child() => continue,
            "type_identifier" | "." => name.push_str(&text[token.byte_range()]),
            _ => {}
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Cow::Owned(name);
            }
        }
    }
}

fn highlighted(text: &str) -> String {
    let mut units = text.encode_utf16();
    let mut label = String::from_utf16_lossy(&units.by_ref().take(100).collect::<Vec<_>>());
    if units.next().is_some() {
        label.push_str("...");
    }
    label
        .split([' ', '\t', '\n'])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
