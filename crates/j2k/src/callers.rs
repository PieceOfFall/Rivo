//! Only use calls bound to a converted accessor. Keep the original receiver
//! and expression tokens, including nested calls in setter arguments.
use crate::emit::Accessor;
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{Resolver, Snapshot};
use rivo_syntax::{Lang, UseKind, syntax_tree};
use std::{collections::BTreeMap, ops::Range};

type Edit = (Range<usize>, String);

pub(super) fn rewrite(
    p: &Project,
    db: &Snapshot,
    bindings: &BTreeMap<u32, Vec<Accessor>>,
    fix: bool,
    budget: &Budget,
) -> Result<BTreeMap<u32, (String, String)>> {
    let mut resolver = Resolver::new(db);
    let mut uses = BTreeMap::<u32, Vec<_>>::new();
    for (&file, accessors) in bindings {
        for accessor in accessors {
            budget.check()?;
            let def = db.target(file, accessor.offset)?;
            let hits = resolver.usages(def, budget)?;
            ensure!(
                hits.ambiguous.is_empty(),
                "Ambiguous references to {}.{} prevent safe conversion",
                db.path(file),
                db.definition_name(def)
            );
            for id in hits.references {
                if !fix && !bindings.contains_key(&id.file) {
                    continue;
                }
                let reference = db.reference(id);
                ensure!(
                    reference.kind == UseKind::Call,
                    "A method reference to {} in {} cannot be safely rewritten",
                    reference.name,
                    db.path(id.file)
                );
                uses.entry(id.file)
                    .or_default()
                    .push((reference.at, accessor));
            }
        }
    }
    let mut result = BTreeMap::new();
    for (file, refs) in uses {
        let source = db.files[file as usize].checked_text(p)?;
        let lang = db.unit(file).lang;
        let tree = syntax_tree(lang, &source, budget)?;
        let mut edits: Vec<Edit> = Vec::new();
        for (span, accessor) in refs {
            budget.check()?;
            let range = span.range();
            let mut node = tree
                .root_node()
                .named_descendant_for_byte_range(range.start, range.end)
                .context("Invalid accessor location")?;
            let kind = if lang == Lang::Java {
                "method_invocation"
            } else {
                "call_expression"
            };
            while node.kind() != kind {
                node = node.parent().context("Missing call for property")?;
            }
            let args = node
                .child_by_field_name("arguments")
                .or_else(|| {
                    node.named_children(&mut node.walk())
                        .find(|n| n.kind() == "value_arguments")
                })
                .context("Missing accessor argument list")?;
            ensure!(
                range.end <= args.start_byte()
                    && source[range.end..args.start_byte()].trim().is_empty(),
                "Unsupported accessor trivia"
            );
            let property = if lang == Lang::Kotlin {
                super::emit::identifier(&accessor.field)
            } else {
                accessor.field.clone()
            };
            if accessor.setter {
                ensure!(
                    args.named_child_count() == 1,
                    "Unsupported setter arguments"
                );
                edits.push((range.start..args.start_byte() + 1, format!("{property} = ")));
                edits.push((args.end_byte() - 1..args.end_byte(), String::new()));
            } else {
                ensure!(
                    args.named_child_count() == 0,
                    "Unsupported getter arguments"
                );
                edits.push((range.start..args.end_byte(), property));
            }
        }
        edits.sort_by_key(|(span, _)| span.start);
        let mut edited = source.clone();
        let mut previous = source.len();
        for (range, replacement) in edits.into_iter().rev() {
            ensure!(range.end <= previous, "Overlapping accessor edits");
            previous = range.start;
            edited.replace_range(range, &replacement);
        }
        result.insert(file, (source, edited));
    }
    Ok(result)
}
