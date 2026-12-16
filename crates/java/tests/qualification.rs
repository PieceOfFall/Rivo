//! Public type lookup must be stable across readers and snapshot generations.
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{Index, Resolver, Snapshot, SymbolId};
use std::fs;

fn only(db: &Snapshot, name: &str) -> SymbolId {
    match db.types_named(name) {
        [id] => *id,
        other => panic!("Expected one definition for {name}, got {other:?}"),
    }
}

#[test]
fn repeated_names_respect_imports_enclosing_class_and_inherited_types() -> Result<()> {
    let home = tempfile::tempdir()?;
    fs::write(
        home.path().join("Scope.java"),
        r#"package graph;
import external.Token;
class Base { static class Token {} }
class Child extends Base {}
class Local { static class Token {} }
class Outside {}
"#,
    )?;
    let index = Index::new(Project::open(home.path())?);
    let db = index.refresh(&Budget::seconds(5))?;
    let cases = [
        ("graph.Local", "graph.Local.Token"),
        ("graph.Outside", "external.Token"),
        ("graph.Child", "graph.Base.Token"),
    ];
    for _ in 0..4 {
        for (class, expected) in cases {
            let caller = only(&db, class);
            let r = Resolver::new(&db);
            assert_eq!(r.java_type_text(caller, "Token"), expected);
            assert_eq!(r.java_type_text(caller, "Token[]"), format!("{expected}[]"));
        }
    }
    Ok(())
}

#[test]
fn changed_imports_and_new_declarations_do_not_reuse_old_misses_or_bindings() -> Result<()> {
    let home = tempfile::tempdir()?;
    let scope = home.path().join("Scope.java");
    let other = home.path().join("Other.java");
    let original = "package example; import first.Foo; class Scope {}";
    fs::write(&scope, original)?;
    fs::write(&other, "package example; class Other {}")?;
    let index = Index::new(Project::open(home.path())?);
    let budget = Budget::seconds(5);
    let old = index.refresh(&budget)?;
    let lookup = |db: &Snapshot, name: &str| {
        Resolver::new(db).java_type_text(only(db, "example.Scope"), name)
    };
    assert_eq!(lookup(&old, "Foo"), "first.Foo");
    assert_eq!(lookup(&old, "Token"), "Token");
    fs::write(&scope, original.replace("first", "third"))?;
    fs::write(&other, "package example; class Token {}")?;
    index.invalidate("Scope.java");
    index.invalidate("Other.java");
    let new = index.snapshot(&budget)?;
    for _ in 0..3 {
        assert_eq!(lookup(&new, "Foo"), "third.Foo");
        assert_eq!(lookup(&old, "Foo"), "first.Foo");
        assert_eq!(lookup(&new, "Token"), "example.Token");
        assert_eq!(lookup(&old, "Token"), "Token");
    }
    Ok(())
}

#[test]
fn a_temporary_catalog_does_not_supply_or_consume_project_only_answers() -> Result<()> {
    let home = tempfile::tempdir()?;
    fs::write(
        home.path().join("Scope.java"),
        "package example; import first.*; import second.*; class Scope {}",
    )?;
    let db = Index::new(Project::open(home.path())?).refresh(&Budget::seconds(5))?;
    let scope = only(&db, "example.Scope");
    for name in ["Token", "Entry"] {
        let a = |s: &str| s.starts_with("first.");
        let b = |s: &str| s.starts_with("second.");
        if name == "Entry" {
            assert_eq!(Resolver::new(&db).java_type_text(scope, name), name);
        }
        assert_eq!(
            Resolver::new(&db)
                .with_type_catalog(&a)
                .java_type_text(scope, name),
            format!("first.{name}")
        );
        assert_eq!(Resolver::new(&db).java_type_text(scope, name), name);
        assert_eq!(
            Resolver::new(&db)
                .with_type_catalog(&b)
                .java_type_text(scope, name),
            format!("second.{name}")
        );
    }
    Ok(())
}

#[test]
fn concurrent_readers_keep_their_scope_when_many_distinct_names_are_looked_up() -> Result<()> {
    let home = tempfile::tempdir()?;
    for i in 0..4 {
        fs::write(
            home.path().join(format!("Reader{i}.java")),
            format!("package example; import library{i}.Key; class Reader{i} {{}}"),
        )?;
    }
    let index = Index::new(Project::open(home.path())?);
    let db = index.refresh(&Budget::seconds(5))?;
    std::thread::scope(|threads| {
        for i in 0..4 {
            let view = &db;
            let id = only(view, &format!("example.Reader{i}"));
            threads.spawn(move || {
                let r = Resolver::new(view);
                let imported = format!("library{i}.Key");
                for n in 0..3_000 {
                    let unknown = format!("Unknown{n}");
                    assert_eq!(r.java_type_text(id, &unknown), unknown);
                    assert_eq!(r.java_type_text(id, "Key"), imported);
                }
            });
        }
    });
    Ok(())
}
