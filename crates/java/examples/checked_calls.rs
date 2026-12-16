//! Compare every Java call against full exception resolution on a local checkout.
//! This checks a negative filter for false negatives, independently of which
//! calls can propagate through enclosing try blocks.
use anyhow::{Context, Result, ensure};
use rivo_core::{Budget, Project};
use rivo_java::{Index, RefId, Resolver, SymbolId};
use rivo_syntax::{Lang, UseKind};

fn main() -> Result<()> {
    let p = Project::open(
        std::env::args_os()
            .nth(1)
            .context("Expected a project root")?,
    )?;
    let budget = Budget::seconds(300);
    let db = Index::new(p).snapshot(&budget)?;
    let (mut sites, mut kept, mut checked) = (0, 0, 0);
    for (file, src) in db.files.iter().enumerate() {
        if src.unit.lang != Lang::Java {
            continue;
        }
        let mut resolver = Resolver::new(&db);
        for (local, r) in src.unit.refs.iter().enumerate() {
            if local.is_multiple_of(128) {
                budget.check()?;
            }
            if !matches!(r.kind, UseKind::Call | UseKind::New | UseKind::MethodRef) {
                continue;
            }
            sites += 1;
            let id = RefId {
                file: file as u32,
                local: local as u32,
            };
            let selected = resolver.may_throw_at(id);
            kept += usize::from(selected);
            let Some(types) = resolver.call_exceptions(id) else {
                continue;
            };
            for t in types {
                let bound = r.owner().and_then(|local| {
                    resolver.exception_bound(
                        SymbolId {
                            file: id.file,
                            local,
                        },
                        &t,
                    )
                });
                if resolver.checked_exception(id.file, bound.as_deref().unwrap_or(&t)) {
                    checked += 1;
                    ensure!(
                        selected,
                        "Missed {}:{} {} {:?} {}",
                        src.path,
                        r.at.line,
                        r.name,
                        r.kind,
                        t
                    );
                }
            }
        }
    }
    println!("{sites} sites, {kept} candidates, {checked} known checked throws");
    Ok(())
}
