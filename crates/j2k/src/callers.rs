//! Only use calls bound to a converted accessor. Keep the original receiver
//! and expression tokens, including nested calls in setter arguments.
use crate::emit::Accessor;
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{Resolver, Snapshot};
use rivo_syntax::{Lang, UseKind, syntax_tree};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

struct Edit {
    range: Range<usize>,
    replacement: String,
    setter: bool,
}
pub(super) struct Rewrite {
    pub source: String,
    pub edited: String,
    /// End offsets of generated setter targets in the rewritten text.
    /// A second rendering pass must distinguish these calls from direct writes.
    pub setter_ends: BTreeSet<usize>,
}

pub(super) fn rewrite(
    p: &Project,
    db: &Snapshot,
    bindings: &BTreeMap<u32, Vec<Accessor>>,
    fix: bool,
    budget: &Budget,
) -> Result<BTreeMap<u32, Rewrite>> {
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
                if !bindings.contains_key(&id.file)
                    && (!fix || (!accessor.jvm_field && db.unit(id.file).lang == Lang::Java))
                {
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
            // Keep implicit instance access bound to the field when a
            // parameter or a local variable happens to have the same name.
            let property = if lang == Lang::Java && node.child_by_field_name("object").is_none() {
                format!("this.{}", accessor.field)
            } else if lang == Lang::Kotlin {
                super::emit::identifier(&accessor.field)
            } else {
                accessor.field.clone()
            };
            if accessor.setter {
                ensure!(
                    args.named_child_count() == 1,
                    "Unsupported setter arguments"
                );
                edits.push(Edit {
                    range: range.start..args.start_byte() + 1,
                    replacement: property,
                    setter: true,
                });
                edits.push(Edit {
                    range: args.end_byte() - 1..args.end_byte(),
                    replacement: String::new(),
                    setter: false,
                });
            } else {
                ensure!(
                    args.named_child_count() == 0,
                    "Unsupported getter arguments"
                );
                edits.push(Edit {
                    range: range.start..args.end_byte(),
                    replacement: property,
                    setter: false,
                });
            }
        }
        edits.sort_by_key(|edit| edit.range.start);
        let mut edited = String::with_capacity(source.len());
        let mut previous = 0;
        let mut setter_ends = BTreeSet::new();
        for Edit {
            range,
            replacement,
            setter,
        } in edits
        {
            ensure!(range.start >= previous, "Overlapping accessor edits");
            edited.push_str(&source[previous..range.start]);
            edited.push_str(&replacement);
            if setter {
                setter_ends.insert(edited.len());
                edited.push_str(" = ");
            }
            previous = range.end;
        }
        edited.push_str(&source[previous..]);
        result.insert(
            file,
            Rewrite {
                source,
                edited,
                setter_ends,
            },
        );
    }
    Ok(result)
}
