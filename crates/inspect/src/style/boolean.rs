//! Mirrors IDEA's `BooleanMethodIsAlwaysInvertedLocalInspection`: flags a
//! non-overriding `boolean`-returning method when all of its call sites (>= 2)
//! are directly negated with `!`.
use crate::{Collector, Severity};
use anyhow::Result;
use rivo_java::{Resolver, SymbolId};
use rivo_syntax::{Kind, Lang, UseKind, syntax_tree};
use std::collections::HashSet;
use tree_sitter::Node;

pub(super) const RULE: &str = "BooleanMethodIsAlwaysInverted";
const SEARCH_FILE_LIMIT: usize = 10;

pub(crate) fn check(
    report: &mut Collector<'_>,
    r: &mut Resolver<'_>,
    file: u32,
    root: Node<'_>,
    text: &str,
) -> Result<()> {
    if report
        .profile
        .level(RULE, Severity::Warning)
        .is_none_or(|s| s < report.minimum)
    {
        return Ok(());
    }
    let db = r.db;
    let unit = db.unit(file);
    for (n, s) in unit.symbols.iter().enumerate() {
        if n % 32 == 0 {
            report.budget.check()?;
        }
        if s.kind != Kind::Method || s.ty != "boolean" || s.annotated("Override").is_some() {
            continue;
        }
        let id = SymbolId {
            file,
            local: n as u32,
        };
        if crate::suppression::java(root, text, s.at.start as usize, RULE) {
            continue;
        }
        let same_name = db.named(&s.name);
        if same_name.iter().any(|&other| r.overrides(id, other)) {
            continue;
        }
        if let Some(owner) = db.owner_type(id) {
            let parent = db.symbol(owner);
            if parent.kind == Kind::Annotation {
                continue;
            }
            if !s.has_flag("private")
                && !s.has_flag("static")
                && parent
                    .parents
                    .iter()
                    .any(|p| db.types_named(&r.type_name(owner, p)).is_empty())
            {
                continue;
            }
        }
        let refs = db.references_named(&s.name);
        if refs.len() < 2 || refs.len() > 512 {
            continue;
        }
        if !s.has_flag("private") {
            let mut files = HashSet::new();
            let too_many = refs.iter().any(|site| {
                !db.path(site.file).ends_with(".class")
                    && files.insert(site.file)
                    && files.len() > SEARCH_FILE_LIMIT
            });
            if too_many {
                continue;
            }
        }
        let mut inverted = 0usize;
        let mut eligible = true;
        for &site in refs {
            let v = db.reference(site);
            if s.has_flag("private") && site.file != file {
                continue;
            }
            if !matches!(v.kind, UseKind::Call | UseKind::MethodRef) {
                continue;
            }
            let Some(def) = r.definition(site) else {
                continue;
            };
            if def.symbol != id {
                continue;
            }
            if v.kind == UseKind::MethodRef {
                eligible = false;
                break;
            }
            let is_inv = if site.file == file {
                call_is_inverted_in(root, text, v.at.start as usize)
            } else if let Ok(src) = db.files[site.file as usize].checked_text(report.project)
                && let Ok(tree) = syntax_tree(Lang::Java, &src, report.budget)
            {
                call_is_inverted_in(tree.root_node(), &src, v.at.start as usize)
            } else {
                false
            };
            if is_inv {
                inverted += 1;
            } else {
                eligible = false;
                break;
            }
        }
        if eligible && inverted >= 2 {
            let at = report.lines.position(s.at.start as usize)?;
            report.add(
                at,
                Severity::Warning,
                Some(RULE),
                format!("Calls to boolean method '{}()' are always inverted", s.name),
            );
        }
    }
    Ok(())
}

fn call_is_inverted_in(root: Node<'_>, text: &str, name_start: usize) -> bool {
    let Some(mut cur) = root.descendant_for_byte_range(name_start, name_start) else {
        return false;
    };
    while cur.kind() != "method_invocation" {
        let Some(p) = cur.parent() else {
            return false;
        };
        cur = p;
    }
    let Some(parent) = cur.parent() else {
        return false;
    };
    parent.kind() == "unary_expression"
        && parent
            .child_by_field_name("operator")
            .is_some_and(|op| &text[op.byte_range()] == "!")
}
