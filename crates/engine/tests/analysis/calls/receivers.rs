//! Distinguish unqualified, explicit this and lexically enclosing instances.
use super::{Config, Engine, IN, OUT, Result, calls, fs, json};

#[tokio::test]
async fn only_implicit_calls_on_a_derived_declaration_reach_the_extra_root_search() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Base.java"),
        r#"package example;
interface Root { void finish(); }
interface Api extends Root { void finish(); }
class Base implements Api {
    public void finish() {}
    void mixed(Base other) { finish(); this.finish(); other.finish(); }
    class Nested {
        void outer() { finish(); }
        void qualified() { Base.this.finish(); }
    }
}
class Child extends Base { public void finish() {} void implicit() { finish(); } }
"#,
    )?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    for (name, expected) in [
        (
            "Api",
            [
                "mixed(Base) [4 usages",
                "outer() [2 usages",
                "qualified() [filePath=",
                "implicit() [2 usages",
            ],
        ),
        (
            "Base",
            [
                "mixed(Base) [6 usages",
                "outer() [2 usages",
                "qualified() [2 usages",
                "implicit() [2 usages",
            ],
        ),
        (
            "Child",
            [
                "mixed(Base) [3 usages",
                "outer() [filePath=",
                "qualified() [filePath=",
                "implicit() [2 usages",
            ],
        ),
    ] {
        let tree = calls(
            &e,
            &format!("example.{name}.finish"),
            IN,
            json!({"depth":1}),
        )
        .await?;
        for row in expected {
            assert!(tree.contains(row), "{name} {row}\n{tree}");
        }
    }
    for name in ["outer", "qualified"] {
        let tree = calls(
            &e,
            &format!("example.Base.Nested.{name}"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        assert!(tree.contains("example.Base.finish()"), "{tree}");
    }
    Ok(())
}

#[tokio::test]
async fn invalid_lexical_receivers_never_bind_an_unrelated_outer_method() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Outer.java"),
        r#"class Outer {
    int value() { return 1; }
    class Hidden {
        int value(int other) { return other; }
        int noApplicableOverload() { return value(); }
        int correct() { return Outer.this.value(); }
    }
    static class StaticBoundary {
        int noInstance() { return value(); }
        int noQualifiedInstance() { return Outer.this.value(); }
    }
    class Nested { int wrongReceiver() { return this.value(); } }
}
class Sibling { int unrelated() { return Outer.this.value(); } }
"#,
    )?;
    let e = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let tree = calls(&e, "Outer.value()", IN, json!({"depth":1})).await?;
    assert!(tree.contains("Outer.Hidden.correct()"), "{tree}");
    assert_eq!(tree.matches("treePath=[\"").count(), 1, "{tree}");
    Ok(())
}
