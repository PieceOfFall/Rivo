//! Java 8 overload phases and per-module API changes.
use anyhow::Result;
use rivo_core::{Budget, Project};
use rivo_java::{Index, Resolver};
use std::fs;

#[test]
fn strict_conversions_precede_boxing_and_the_specific_parameter_set_wins() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = r#"import java.util.*;
class Cases {
  void contents(Collection<?> x){}
  void contents(List<?> x){}
  void read(String x){}
  void read(CharSequence x){}
  void fixed(double a,double b,double c,double d){}
  void fixed(Byte a,byte b,byte c,byte d){}
  void passed(Object o){}
  void passed(String... values){}
  void some(String s,Object o){}
  void some(CharSequence s,String v){}
  public void run(byte n){
    contents(new ArrayList<String>());
    read(null);
    fixed(n,n,n,n);
    passed(new String[]{"x"});
    some("string","value");
  }
}"#;
    fs::write(dir.path().join("Cases.java"), source)?;
    let db = Index::new(Project::open(dir.path())?).refresh(&Budget::seconds(5))?;
    let mut resolver = Resolver::new(&db);
    for (line, decl) in [(14, 4), (15, 5), (16, 7), (17, 10)] {
        let binding = resolver.at("Cases.java", line, 5)?;
        assert_eq!(db.symbol(binding.symbol).at.line, decl, "line {line}");
    }
    assert!(
        resolver
            .at("Cases.java", 18, 5)
            .unwrap_err()
            .to_string()
            .contains("Ambiguous target"),
        "neither overload dominates both parameters"
    );
    Ok(())
}

#[test]
fn changing_only_the_release_drops_old_bindings_but_keeps_continuing_readers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = format!(
        "class Entry {{ static void call(Object o){{}} static void call(Comparable<?> t){{}} static void test(){{ {} }} }}",
        "call(new StringBuilder());".repeat(40)
    );
    fs::write(dir.path().join("Entry.java"), &source)?;
    let budget = Budget::seconds(10);
    let index = Index::new(Project::open(dir.path())?);
    let load = |release: u16| -> Result<_> {
        fs::write(
            dir.path().join("pom.xml"),
            format!(
                "<project><artifactId>app</artifactId><properties><java.version>{release}</java.version></properties></project>"
            ),
        )?;
        index.invalidate("pom.xml");
        index.snapshot(&budget)
    };
    let old = load(8)?;
    let object = old.lookup("Entry.call(Object)")?;
    assert_eq!(
        Resolver::new(&old)
            .usages(object.into(), &budget)?
            .references
            .len(),
        40
    );
    assert_eq!(old.cached_reference_count(), 40);
    let modern = load(11)?;
    assert_eq!(modern.stats.reused, 1);
    assert_eq!(modern.stats.parsed, 0);
    assert_eq!(modern.cached_reference_count(), 0);
    assert_eq!(
        Resolver::new(&modern)
            .usages(object.into(), &budget)?
            .references
            .len(),
        0
    );
    assert_eq!(
        Resolver::new(&old)
            .usages(object.into(), &budget)?
            .references
            .len(),
        40
    );
    let overlay = modern.overlay([(0, source.as_str())], &budget)?;
    assert_eq!(overlay.release(0), Some(11));
    fs::remove_file(dir.path().join("pom.xml"))?;
    index.invalidate("pom.xml");
    let unknown = index.snapshot(&budget)?;
    assert_eq!(
        Resolver::new(&unknown)
            .usages(object.into(), &budget)?
            .ambiguous
            .len(),
        40
    );
    Ok(())
}

#[test]
fn java8_lambda_targets_exclude_classes_arrays_and_mismatched_arity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = r#"import java.util.function.*;
import java.util.concurrent.Callable;
class Cases {
  static class Message {}
  interface Format { String render(String s); }
  void state(boolean check, String message){}
  void state(boolean check, Supplier<String> message){}
  void call(Message m){}
  void call(Format f){}
  void print(Supplier<String> f){}
  void print(Function<String, String> f){}
  void pick(Object[] a){}
  void pick(Supplier<String> f){}
  void both(Supplier<String> f){}
  void both(Callable<String> f){}
  void build(String... s){}
  void build(Supplier<String>... s){}
  void run(String text) {
    state(text != null, () -> "missing");
    state(text != null, "missing");
    call(s -> s.trim());
    print(() -> text);
    print(s -> s.trim());
    pick(() -> text);
    both(() -> text);
    build(() -> text);
    state(true, text::trim);
  }
}"#;
    fs::write(dir.path().join("Cases.java"), source)?;
    let db = Index::new(Project::open(dir.path())?).refresh(&Budget::seconds(5))?;
    let mut resolver = Resolver::new(&db);
    for (line, decl) in [
        (19, 7),
        (20, 6),
        (21, 9),
        (22, 10),
        (23, 11),
        (24, 13),
        (26, 17),
        (27, 7),
    ] {
        let binding = resolver.at("Cases.java", line, 5)?;
        assert_eq!(db.symbol(binding.symbol).at.line, decl, "line {line}");
    }
    let error = resolver.at("Cases.java", 25, 5).unwrap_err();
    assert!(error.to_string().contains("Ambiguous target"), "{error}");
    Ok(())
}

// Generic supertypes feed framework repository discovery as well as Java navigation.
#[test]
fn declared_variables_survive_generic_ancestry_but_raw_subclasses_erase_their_parents() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Repositories.java"),
        r#"package db;
interface Repository<T, K> {}
class Entry {}
interface Fixed<K> extends Repository<Entry, K> {}
interface Typed extends Fixed<String> {}
interface Raw extends Fixed {}
"#,
    )?;
    let db = Index::new(Project::open(dir.path())?).refresh(&Budget::seconds(5))?;
    let r = Resolver::new(&db);
    let parents = |name: &str| r.generic_supertypes(db.types_named(name)[0]);
    assert!(
        parents("db.Fixed")
            .contains(&("db.Repository".into(), vec!["db.Entry".into(), "K".into()]))
    );
    assert!(parents("db.Typed").contains(&(
        "db.Repository".into(),
        vec!["db.Entry".into(), "String".into()]
    )));
    assert!(parents("db.Raw").is_empty());
    Ok(())
}
