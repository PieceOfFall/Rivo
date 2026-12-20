//! JavaSuppressionUtil resolves the first attribute, then visits the
//! elements of a single array. A constant expression written directly in
//! the attribute and a reference to a constant variable are different PSI.
use super::Ranges;
use crate::Collector;
use anyhow::Result;
use rivo_classpath::CheckClasspath;
use rivo_core::{Budget, Project};
use rivo_java::{Resolver, SymbolId, annotations};
use rivo_syntax::javadoc;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tree_sitter::{Node, Tree};

struct Values<'a, 'db> {
    resolver: &'a mut Resolver<'db>,
    classpath: &'a CheckClasspath,
    project: &'a Project,
    budget: &'a Budget,
    file: u32,
    text: &'a str,
    tree: &'a Tree,
    constants: HashMap<SymbolId, Option<Arc<str>>>,
}

impl Values<'_, '_> {
    fn string(&mut self, node: Node<'_>) -> Result<Option<Arc<str>>> {
        self.budget.check()?;
        let reference = match node.kind() {
            "string_literal" => {
                return Ok(
                    rivo_java::java_string_literal(&self.text[node.byte_range()]).map(Arc::from),
                );
            }
            "identifier" => node,
            "field_access" => {
                let Some(field) = node.child_by_field_name("field") else {
                    return Ok(None);
                };
                field
            }
            _ => return Ok(None),
        };
        let Some(site) = self
            .resolver
            .db
            .reference_at(self.file, reference.start_byte() as u32)
        else {
            return Ok(None);
        };
        let Some(definition) = self.resolver.definition(site) else {
            return Ok(None);
        };
        if definition.parameter.is_some() {
            return Ok(None);
        }
        let id = definition.symbol;
        if let Some(cached) = self.constants.get(&id) {
            return Ok(cached.clone());
        }
        let value = self.resolver.string_constant(
            id,
            (self.file, self.text, self.tree),
            self.project,
            self.budget,
            |owner, field| self.classpath.constant_literal(owner, field, self.budget),
        )?;
        let value = value.map(Arc::<str>::from);
        self.constants.insert(id, value.clone());
        Ok(value)
    }

    fn attributes(&mut self, annotation: Node<'_>, mut add: impl FnMut(Arc<str>)) -> Result<()> {
        let Some(args) = annotation.child_by_field_name("arguments") else {
            return Ok(());
        };
        let Some(first) = args
            .named_children(&mut args.walk())
            .find(|n| !n.is_extra())
        else {
            return Ok(());
        };
        let value = if first.kind() == "element_value_pair" {
            let Some(value) = first.child_by_field_name("value") else {
                return Ok(());
            };
            value
        } else {
            first
        };
        if value.kind() == "element_value_array_initializer" {
            for element in value.named_children(&mut value.walk()) {
                if let Some(ids) = self.string(element)? {
                    add(ids);
                }
            }
        } else if let Some(ids) = self.string(value)? {
            add(ids);
        }
        Ok(())
    }
}

pub(super) fn collect(
    scopes: &mut Ranges,
    tree: &Tree,
    text: &str,
    resolver: &mut Resolver<'_>,
    file: u32,
    classpath: &CheckClasspath,
    report: &Collector<'_>,
) -> Result<()> {
    if !text.contains("SuppressWarnings") && !text.contains("Generated") {
        return Ok(());
    }
    let db = resolver.db;
    let unit = db.unit(file);
    let mut seen = HashSet::new();
    let mut annotated = HashSet::new();
    let mut values = Values {
        resolver,
        classpath,
        project: report.project,
        budget: report.budget,
        file,
        text,
        tree,
        constants: HashMap::new(),
    };
    for (index, symbol) in unit.symbols.iter().enumerate() {
        if index.is_multiple_of(128) {
            report.budget.check()?;
        }
        let id = SymbolId {
            file,
            local: index as u32,
        };
        let parameters = symbol
            .params
            .iter()
            .flat_map(|p| unit.parameter_annotations(p));
        for annotation in symbol.annotations.iter().chain(parameters) {
            if !matches!(
                annotations::short(&annotation.name),
                "Generated" | "SuppressWarnings"
            ) || !seen.insert(annotation.at.start)
            {
                continue;
            }
            let at = annotation.at.range();
            let Some(node) = tree
                .root_node()
                .named_descendant_for_byte_range(at.start, at.end)
            else {
                continue;
            };
            let Some(owner) = node
                .parent()
                .filter(|n| n.kind() == "modifiers")
                .and_then(|modifiers| modifiers.parent())
            else {
                continue;
            };
            let mut range = owner.byte_range();
            if let Some(doc) = javadoc::attached_range(unit, text, range.start, db.release(file)) {
                range.start = doc.start;
            }
            // Type inference normally strips java.lang. before resolving a
            // short name. An explicit qualified name must keep its binding
            // even when a source annotation shadows the implicit import.
            let resolved;
            let name = if annotation.name.contains('.') {
                annotation.name.as_str()
            } else {
                resolved = values.resolver.type_name(id, &annotation.name);
                resolved.as_str()
            };
            match name {
                "javax.annotation.Generated"
                | "javax.annotation.processing.Generated"
                | "jakarta.annotation.Generated" => scopes.push((range, Arc::from("all"))),
                "java.lang.SuppressWarnings" | "SuppressWarnings" => {
                    if name == "SuppressWarnings"
                        && values
                            .resolver
                            .referenced_class(file, Some(id.local), &annotation.name)
                            .is_some_and(|class| db.fqn(class) != "java.lang.SuppressWarnings")
                    {
                        continue;
                    }
                    // AnnotationUtil.findAnnotation returns the first match.
                    if annotated.insert(owner.id()) {
                        values.attributes(node, |list| scopes.push((range.clone(), list)))?;
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}
