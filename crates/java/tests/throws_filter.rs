//! A negative answer must remain valid when a second file changes below it.
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{Index, RefId, Resolver, Snapshot};
use rivo_syntax::UseKind;
use std::fs;

fn check_calls(db: &Snapshot, expected: &[(&str, bool)]) -> Result<()> {
    let file = db.file("Use.java")?;
    let resolver = Resolver::new(db);
    let mut got = Vec::new();
    for (local, r) in db.unit(file).refs.iter().enumerate() {
        if matches!(r.kind, UseKind::Call | UseKind::New | UseKind::MethodRef) {
            got.push((
                r.name.as_str(),
                resolver.may_throw_at(RefId {
                    file,
                    local: local as u32,
                }),
            ));
        }
    }
    assert_eq!(got, expected);
    Ok(())
}

#[test]
fn filter_preserves_variadic_generic_and_deferred_calls_and_tracks_hierarchy_edits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Use.java"),
        r#"package p;
class Use {
    void run(Worker w, java.io.IOException problem) {
        w.readOnce();
        w.readOnce(1);
        w.grouped("x");
        w.grouped("x",1,2);
        w.forward(problem);
        w.deferredWork();
        java.util.function.IntConsumer c = w::deferredWork;
        w.undocumented();
        w.failure();
        w.external();
        new Worker(1);
        new Worker();
        Thread.sleep(23);
    }
}"#,
    )?;
    let worker = dir.path().join("Worker.java");
    fs::write(
        &worker,
        r#"package p;
class Worker {
    Worker() {}
    Worker(int tag) throws Failure {}
    void readOnce() {}
    void readOnce(int n) throws java.io.IOException {}
    void grouped(String name, int... ids) throws java.io.IOException {}
    <T extends Exception> void forward(T e) throws T {}
    void deferredWork() {}
    void deferredWork(int n) throws java.io.IOException {}
    void undocumented() {}
    void failure() throws Failure {}
    void external() throws missing.LibraryException {}
}
"#,
    )?;
    let failure = dir.path().join("Failure.java");
    fs::write(
        &failure,
        "package p; class Failure extends RuntimeException {}",
    )?;
    let index = Index::new(Project::open(dir.path())?);
    let budget = Budget::seconds(12);
    let first = index.snapshot(&budget)?;
    let expected = |checked| {
        [
            ("readOnce", false),
            ("readOnce", true),
            ("grouped", true),
            ("grouped", true),
            ("forward", true),
            ("deferredWork", false),
            ("deferredWork", true),
            ("undocumented", false),
            ("failure", checked),
            ("external", true),
            ("Worker", checked),
            ("Worker", false),
            ("sleep", true),
        ]
    };
    check_calls(&first, &expected(false))?;
    fs::write(&failure, "package p; class Failure extends Exception {}")?;
    let second = index.refresh(&budget)?;
    check_calls(&second, &expected(true))?;
    check_calls(&first, &expected(false))?;
    Ok(())
}
