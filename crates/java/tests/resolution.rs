use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{Index, Resolver, Snapshot};
use std::{fs, sync::Arc};

fn sample() -> Result<Arc<Snapshot>> {
    let dir = tempfile::tempdir()?;
    for (name, src) in [
        (
            "a/Pet.java",
            r#"package a; public class Pet { public String name(){ return ""; } }"#,
        ),
        (
            "a/Box.java",
            r#"package a; public class Box<T> { T value; public T get(){ return value; } }"#,
        ),
        (
            "a/Store.java",
            r#"package a;
            public class Store extends Box<Pet> {
                public Pet fetch(Integer id) { return null; }
                public Pet fetch(String name) { return null; }
                public Pet fetch(String name, boolean strict) { return null; }
                public Pet fetch(long number) { return null; }
                public <T> T echo(T item){return item;}
            }"#,
        ),
        (
            "b/Other.java",
            r#"package b; public class Other { public void fetch(Integer id) {} }"#,
        ),
        (
            "b/Use.java",
            r#"package b;
import a.Store;
import a.Pet;
class Use {
  private Store store;
  String call(Integer id, Other other){
    other.fetch(id);
    var pet = store.fetch(id);
    store.fetch(42);
    store.fetch(pet.name());
    store.fetch("name",true);
    store.fetch(null);
    store.get().name();
    store.echo(pet).name();
    return pet.name();
  }
}"#,
        ),
    ] {
        let p = dir.path().join(name);
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, src)?;
    }
    Index::new(Project::open(dir.path())?).snapshot(&Budget::seconds(5))
}

#[test]
fn receiver_and_argument_types_select_the_corresponding_overload() -> Result<()> {
    let db = sample()?;
    let mut r = Resolver::new(&db);
    for (line, expected) in [
        (7, "b.Other.fetch(Integer)"),
        (8, "a.Store.fetch(Integer)"),
        (9, "a.Store.fetch(long)"),
        (10, "a.Store.fetch(String)"),
        (11, "a.Store.fetch(String,boolean)"),
    ] {
        let d = r.at(
            "b/Use.java",
            line,
            if line == 7 {
                12
            } else if line == 8 {
                22
            } else {
                12
            },
        )?;
        assert_eq!(db.signature(d.symbol), expected);
    }
    assert!(
        r.at("b/Use.java", 12, 12).is_err(),
        "null cannot select String or Integer without more evidence"
    );
    assert!(
        db.lookup("a.Store.fetch")
            .unwrap_err()
            .to_string()
            .contains("a.Store.fetch(Integer)")
    );
    assert_eq!(
        db.signature(db.lookup("Store.fetch(String, boolean)")?),
        "a.Store.fetch(String,boolean)"
    );
    Ok(())
}

#[test]
fn substituting_class_and_method_type_parameters_preserves_chained_calls() -> Result<()> {
    let db = sample()?;
    let mut r = Resolver::new(&db);
    for (line, col) in [(13, 17), (14, 21), (15, 16)] {
        let target = r.at("b/Use.java", line, col)?;
        assert_eq!(db.signature(target.symbol), "a.Pet.name()");
    }
    Ok(())
}

#[test]
fn local_names_shadow_fields_and_parameters_are_navigable() -> Result<()> {
    let db = sample()?;
    let mut r = Resolver::new(&db);
    let param = r.at("b/Use.java", 8, 27)?;
    assert_eq!(param.parameter, Some(0));
    assert_eq!(db.definition_span(param).line, 6);
    assert_eq!(db.definition_span(r.at("b/Use.java", 15, 13)?).line, 8);
    Ok(())
}

#[test]
fn an_unsupported_receiver_cannot_fall_back_to_this() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let java = "class Other { void size(){} } class Current { void size(){}\n void check(Other[] xs) { xs[0].size(); } }";
    fs::write(dir.path().join("Current.java"), java)?;
    let db = Index::new(Project::open(dir.path())?).snapshot(&Budget::seconds(5))?;
    let mut r = Resolver::new(&db);
    let def = r.definition(db.references_named("size")[0]);
    assert_ne!(def, Some(db.lookup("Current.size")?.into()));
    assert_eq!(def, Some(db.lookup("Other.size")?.into()));
    Ok(())
}

#[test]
fn qualified_type_and_nested_types_have_independent_reference_targets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("a.java"),
        "package a; class Box { static class Item{} }",
    )?;
    fs::write(
        dir.path().join("b.java"),
        "package b; class Box {} class Use { a.Box.Item selected = new a.Box.Item(); }",
    )?;
    let budget = Budget::seconds(3);
    let db = Index::new(Project::open(dir.path())?).snapshot(&budget)?;
    let mut resolver = Resolver::new(&db);
    assert_eq!(
        resolver
            .usages(db.lookup("a.Box")?.into(), &budget)?
            .references
            .len(),
        2
    );
    assert_eq!(
        resolver
            .usages(db.lookup("a.Box.Item")?.into(), &budget)?
            .references
            .len(),
        2
    );
    assert_eq!(
        resolver
            .usages(db.lookup("b.Box")?.into(), &budget)?
            .references
            .len(),
        0
    );
    Ok(())
}

#[test]
fn concrete_superclass_members_win_over_interface_contracts_even_through_a_longer_path()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = r#"package p;
interface NamedClose extends java.io.Closeable { void close(); }
class Parent { public void close() {} }
class Middle extends Parent {}
class Derived extends Middle implements NamedClose {}
class Use { void run(Derived d){d.close();} }"#;
    fs::write(dir.path().join("Use.java"), source)?;
    let db = Index::new(Project::open(dir.path())?).snapshot(&Budget::seconds(5))?;
    let mut r = Resolver::new(&db);
    let call = r.at("Use.java", 6, 36)?;
    assert_eq!(db.signature(call.symbol), "p.Parent.close()");
    Ok(())
}

#[test]
fn inherited_java_se_nested_types_participate_in_overload_selection() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = r#"package p;
import javax.tools.JavaFileManager;
import javax.tools.ForwardingJavaFileManager;
abstract class Storage extends ForwardingJavaFileManager<JavaFileManager> {
    Storage(JavaFileManager parent){ super(parent); }
    public void file(Location where){}
    public void file(String file){}
}
class Use {void run(Storage s, JavaFileManager.Location loc){s.file(loc);}}"#;
    fs::write(dir.path().join("Use.java"), source)?;
    let db = Index::new(Project::open(dir.path())?).snapshot(&Budget::seconds(5))?;
    let mut r = Resolver::new(&db);
    let call = r.at("Use.java", 9, 64)?;
    assert_eq!(db.signature(call.symbol), "p.Storage.file(Location)");
    Ok(())
}
