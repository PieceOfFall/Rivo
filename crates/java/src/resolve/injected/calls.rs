//! Read-only JShell files participate in incoming call searches. Their
//! declarations never enter a project's type index or write operations.
use super::{Resolver, Snapshot, SymbolId, accepted_entry};
use crate::{RefId, index::SourceRefKind, resolve::dispatch::incoming::Search};
use anyhow::{Result, ensure};
use parking_lot::Mutex;
use rivo_core::Budget;
use rivo_syntax::{Kind, Lang, UseKind, javadoc::DocReference};
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
};

const MAX_FILES: usize = 8192;
const MAX_ENTRIES: usize = 16384;
const MAX_BYTES: usize = 4 << 20;

#[derive(Default)]
struct Numbers {
    classes: u64,
    methods: u64,
    assigned: HashMap<([u8; 32], u32), (u64, u64)>,
}

/// Each injected file has a stable class name and one holder method per
/// statement. The two counters are independent and scoped to the session.
#[derive(Default)]
pub struct SnippetCalls(Mutex<Numbers>);

pub struct SnippetCaller {
    pub file: u32,
    pub signature: String,
    pub usages: usize,
}

struct Entry {
    range: Range<usize>,
    member: Member,
}

enum Member {
    Named(String),
    Statement(u64),
}

fn entries(text: &str, budget: &Budget) -> Result<(Vec<Entry>, u64)> {
    let tree = rivo_syntax::syntax_tree(Lang::Java, text, budget)?;
    let mut holders = 0;
    let mut result = Vec::new();
    for node in tree.root_node().named_children(&mut tree.walk()) {
        budget.check()?;
        ensure!(result.len() < MAX_ENTRIES, "Too many JShell entries");
        if !accepted_entry(node, budget)? {
            break;
        }
        match node.kind() {
            "import_declaration" | "line_comment" | "block_comment" => (),
            "local_variable_declaration" | "field_declaration" => {
                for var in node.children_by_field_name("declarator", &mut node.walk()) {
                    if let Some(name) = var.child_by_field_name("name") {
                        ensure!(result.len() < MAX_ENTRIES, "Too many JShell entries");
                        result.push(Entry {
                            range: var.byte_range(),
                            member: Member::Named(text[name.byte_range()].to_owned()),
                        });
                    }
                }
            }
            "method_declaration"
            | "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration" => {
                if let Some(name) = node.child_by_field_name("name") {
                    result.push(Entry {
                        range: node.byte_range(),
                        member: Member::Named(text[name.byte_range()].to_owned()),
                    });
                }
            }
            _ => {
                result.push(Entry {
                    range: node.byte_range(),
                    member: Member::Statement(holders),
                });
                holders += 1;
            }
        }
    }
    Ok((result, holders))
}

impl SnippetCalls {
    fn key(db: &Snapshot, file: u32, start: u32) -> ([u8; 32], u32) {
        let mut hash = blake3::Hasher::new();
        hash.update(db.path(file).as_bytes());
        hash.update(&db.unit(file).hash);
        (*hash.finalize().as_bytes(), start)
    }

    /// Generating quick documentation opens each Java injection attached
    /// to this declaration, even before the first hierarchy search.
    pub fn document(&self, db: &Snapshot, id: SymbolId, budget: &Budget) -> Result<()> {
        let mut bytes = 0;
        for link in &db.unit(id.file).doc_references {
            if !link.is_java_snippet || link.context != Some(id.local) {
                continue;
            }
            budget.check()?;
            let key = Self::key(db, id.file, link.start);
            if self.0.lock().assigned.contains_key(&key) {
                continue;
            }
            bytes += link.text.len();
            ensure!(bytes <= MAX_BYTES, "Java example search limit exceeded");
            let (_, holders) = entries(&link.text, budget)?;
            self.ids(key, holders);
        }
        Ok(())
    }

    fn ids(&self, key: ([u8; 32], u32), holders: u64) -> (u64, u64) {
        let mut state = self.0.lock();
        if let Some(&ids) = state.assigned.get(&key) {
            return ids;
        }
        if state.assigned.len() >= MAX_FILES {
            state.assigned.clear();
        }
        let numbers = (state.classes, state.methods);
        state.classes += 1;
        state.methods += holders;
        state.assigned.insert(key, numbers);
        numbers
    }

    pub fn project(
        &self,
        db: &Snapshot,
        target: SymbolId,
        budget: &Budget,
    ) -> Result<Vec<SnippetCaller>> {
        let name = &db.symbol(target).name;
        let mut found = Vec::new();
        let mut bytes = 0usize;
        for (i, site) in db.source_refs_named(name).iter().enumerate() {
            if i % 128 == 0 {
                budget.check()?;
            }
            let SourceRefKind::Javadoc(index) = site.kind else {
                continue;
            };
            let link = &db.unit(site.file).doc_references[index as usize];
            if !link.is_java_snippet {
                continue;
            }
            bytes += link.text.len();
            ensure!(bytes <= MAX_BYTES, "Java example search limit exceeded");
            self.collect(db, site.file, link, target, budget, &mut found)?;
        }
        Ok(found)
    }

    /// Appended declarations have no project-use postings. Inspect only
    /// annotated source files already selected by the SDK name index.
    pub fn attached(
        &self,
        db: &Snapshot,
        file: u32,
        target: SymbolId,
        budget: &Budget,
    ) -> Result<Vec<SnippetCaller>> {
        let name = &db.symbol(target).name;
        let mut found = Vec::new();
        for link in &db.unit(file).doc_references {
            budget.check()?;
            if link.is_java_snippet && link.text.contains(name) {
                self.collect(db, file, link, target, budget, &mut found)?;
            }
        }
        Ok(found)
    }

    fn collect(
        &self,
        db: &Snapshot,
        file: u32,
        link: &DocReference,
        target: SymbolId,
        budget: &Budget,
        found: &mut Vec<SnippetCaller>,
    ) -> Result<()> {
        let method = db.symbol(target);
        if method.has_flag("private") && !db.in_private_scope(file, link.context, target) {
            return Ok(());
        }
        let Some((view, fragment, offsets)) =
            Resolver::new(db).snippet_view(file, link.context, &link.text, false, budget)?
        else {
            return Ok(());
        };
        let (entries, holders) = entries(&link.text, budget)?;
        let (root, first) = self.ids(Self::key(db, file, link.start), holders);
        let mut resolver = Resolver::new(&view);
        let mut search = if method.kind == Kind::Method
            && !method.has_flag("static")
            && !method.has_flag("private")
            && let Some(owner) = view.owner_type(target)
        {
            Some(Search::new(&resolver, target, owner, budget)?)
        } else {
            None
        };
        let mut counts = BTreeMap::<String, usize>::new();
        for (n, r) in view.unit(fragment).refs.iter().enumerate() {
            if n % 64 == 0 {
                budget.check()?;
            }
            if r.name != method.name || !matches!(r.kind, UseKind::Call | UseKind::MethodRef) {
                continue;
            }
            let Some(span) = offsets.original(r.at.start as usize..r.at.end as usize) else {
                continue;
            };
            let index = entries.partition_point(|e| e.range.end <= span.start);
            let Some(entry) = entries
                .get(index)
                .filter(|e| e.range.start <= span.start && span.end <= e.range.end)
            else {
                continue;
            };
            let site = RefId {
                file: fragment,
                local: n as u32,
            };
            let Some(resolved) = resolver.snippet_definition(site) else {
                continue;
            };
            let count = match search.as_mut() {
                Some(v) => v.reference_count(&mut resolver, site, resolved),
                None => usize::from(resolved == target),
            };
            if count == 0 {
                continue;
            }
            let label = match &entry.member {
                Member::Named(name) => name.clone(),
                Member::Statement(offset) => {
                    format!("_$$jshell_holder_method$${}()", first + offset)
                }
            };
            *counts.entry(label).or_default() += count;
        }
        ensure!(
            found.len() + counts.len() <= MAX_ENTRIES,
            "Too many Java example callers"
        );
        found.extend(counts.into_iter().map(|(label, usages)| SnippetCaller {
            file,
            signature: format!("REPL.$$jshell_root_class$${root}.{label}"),
            usages,
        }));
        Ok(())
    }
}
