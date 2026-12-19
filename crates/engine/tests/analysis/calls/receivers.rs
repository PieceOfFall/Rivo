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

fn receiver_project(file: &str) -> Result<(tempfile::TempDir, std::sync::Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/navigation/call-receivers")
        .join(file);
    fs::copy(source, dir.path().join(file))?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    Ok((dir, engine))
}

#[tokio::test]
async fn qualified_super_selects_the_immediate_interface_or_the_enclosing_superclass() -> Result<()>
{
    let (_dir, engine) = receiver_project("Router.java")?;
    for (name, owner) in [
        ("left", "Left"),
        ("right", "Right"),
        ("base", "Ancestor"),
        ("self", "Router"),
        ("refLeft", "Left"),
        ("refRight", "Right"),
        ("refBase", "Ancestor"),
        ("Nested.nested", "Router.Nested"),
        ("Nested.outer", "Router"),
        ("Nested.outerBase", "Ancestor"),
        ("Nested.fromSuper", "Ancestor"),
        ("Nested.refOuterBase", "Ancestor"),
    ] {
        let result = calls(
            &engine,
            &format!("check.Router.{name}"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        assert!(result.contains(&format!("check.{owner}.msg()")), "{result}");
        assert_eq!(result.lines().count(), 2, "{result}");
    }
    Ok(())
}

#[tokio::test]
async fn an_explicit_type_parameter_receives_members_from_its_declared_upper_bound() -> Result<()> {
    let (_dir, engine) = receiver_project("Aaa.java")?;
    for (name, owner) in [
        ("Base", "Base"),
        ("Parent", "Parent"),
        ("Sibling", "Parent"),
        ("Leaf", "Leaf"),
        ("Child", "Leaf"),
        ("Other", "Other"),
        ("Specific", "Specific"),
    ] {
        let result = calls(
            &engine,
            &format!("check.Aaa.gen{name}"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        assert!(
            result.contains(&format!("check.{owner}.probe()")),
            "{result}"
        );
        assert_eq!(result.lines().count(), 2, "{result}");
    }
    Ok(())
}

#[tokio::test]
async fn each_deepest_super_method_has_independent_reference_and_qualifier_checks() -> Result<()> {
    let (_dir, engine) = receiver_project("Router.java")?;
    for (name, count) in [("Router", 4), ("Child", 3)] {
        let result = calls(
            &engine,
            &format!("check.{name}.msg"),
            IN,
            json!({"depth":1,"maxChildren":60}),
        )
        .await?;
        for caller in [
            "Router.explicit()",
            "Router.Nested.outer()",
            "Router.self()",
            "Dispatch.viaRouter(Router)",
        ] {
            let line = result.lines().find(|s| s.contains(caller)).unwrap_or("");
            assert!(line.contains(&format!("[{count} usages,")), "{result}");
        }
        for direct in ["viaLeft", "viaRight", "viaBase"] {
            let line = result.lines().find(|s| s.contains(direct)).unwrap_or("");
            assert!(line.contains("[filePath="), "{result}");
        }
        assert_eq!(
            result.contains("Child.delegate()"),
            name == "Router",
            "{result}"
        );
        assert_eq!(
            result.lines().count(),
            if name == "Router" { 9 } else { 8 },
            "{result}"
        );
    }
    let side = calls(&engine, "check.Router.side", IN, json!({"depth":1})).await?;
    assert_eq!(side.lines().count(), 1, "{side}");
    let left = calls(&engine, "check.Left.side", IN, json!({"depth":1})).await?;
    assert!(
        left.contains("Router.sideLeft()") && !left.contains("Router.sideRight()"),
        "{left}"
    );
    Ok(())
}

#[tokio::test]
async fn receiver_variables_shadow_types_and_keep_their_own_bounds_through_substitutions()
-> Result<()> {
    let (_dir, e) = receiver_project("Client.java")?;
    for (caller, target) in [
        ("Box.field", "Top"),
        ("Box.implicit", "Top"),
        ("Box.dependent", "Top"),
        ("Box.shadow", "Sub"),
        ("Box.list", "Top"),
        ("Box.listSub", "Sub"),
        ("Box.listUpper", "Top"),
        ("Client.via", "Top"),
        ("Client.viaSub", "Sub"),
        ("Client.both", "Top"),
        ("Client.bothSub", "Sub"),
        ("Client.reference", "Sub"),
        ("Client.array", "Sub"),
        ("Client.box", "Sub"),
        ("Client.upper", "Sub"),
        ("Client.lower", "Top"),
        ("Client.raw", "Top"),
        ("Client.value", "Sub"),
        ("Client.wide", "Top"),
        ("Client.forwarded", "Sub"),
        ("Client.explicitT", "T"),
        ("Client.explicitU", "U"),
    ] {
        let tree = calls(&e, &format!("check.{caller}"), OUT, json!({"depth":1})).await?;
        assert!(tree.contains(&format!("check.{target}.work()")), "{tree}");
        assert_eq!(tree.matches(".work()").count(), 1, "{tree}");
    }
    for name in ["T", "U"] {
        let tree = calls(&e, &format!("check.{name}.work"), IN, json!({"depth":1})).await?;
        assert_eq!(tree.lines().count(), 2, "{tree}");
        assert!(tree.contains(&format!("Client.explicit{name}(")), "{tree}");
    }
    let marks = calls(&e, "check.Mark.mark", IN, json!({"depth":1})).await?;
    assert_eq!(marks.lines().count(), 3, "{marks}");
    Ok(())
}

#[tokio::test]
async fn inherited_object_calls_keep_the_declaring_class_for_arrays_bounds_and_interfaces()
-> Result<()> {
    if rivo_toolchain::jdk::java_home().is_none() {
        return Ok(());
    }
    let (_dir, engine) = receiver_project("Aaa.java")?;
    for (caller, declaration) in [
        ("Other", "java.lang.Object"),
        ("Interface", "java.lang.Object"),
        ("Array", "java.lang.Object"),
        ("OtherMap", "java.lang.Object"),
        ("WildBound", "java.lang.Object"),
        ("GenRole", "java.lang.Object"),
        ("GenOther", "java.lang.Object"),
        ("GenSubject", "check.Subject"),
        ("Subject", "check.Subject"),
        ("Object", "java.lang.Object"),
        ("GenericMap", "java.lang.Object"),
    ] {
        let tree = calls(
            &engine,
            &format!("check.Aab.Aaa{caller}"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        assert!(
            tree.contains(&format!("{declaration}.equals(Object)")),
            "{tree}"
        );
        assert_eq!(tree.matches(".equals(").count(), 1, "{tree}");
    }
    Ok(())
}

#[tokio::test]
async fn parent_method_search_checks_the_captured_qualifier_against_the_original_raw_class()
-> Result<()> {
    let (_dir, engine) = receiver_project("Calls.java")?;
    for (class, raw) in [
        ("Fixed", false),
        ("Loose", true),
        ("Inherited", false),
        ("Raw", true),
    ] {
        let tree = calls(
            &engine,
            &format!("check.{class}.act"),
            IN,
            json!({"depth":1,"maxChildren":60}),
        )
        .await?;
        for site in [
            "base",
            "erased",
            "root",
            "different",
            "exactRef",
            "indirect",
            "boundedRoot",
            "boundGet",
            "get",
        ] {
            assert!(tree.contains(&format!("Calls.{site}(")), "{tree}");
        }
        for site in [
            "wrong", "any", "anyGet", "anyRef", "lower", "upper", "wrongRef", "generic", "derived",
        ] {
            assert_eq!(tree.contains(&format!("Calls.{site}(")), raw, "{tree}");
        }
        assert!(!tree.contains("Calls.bounded("), "{tree}");
        if class == "Fixed" {
            assert_eq!(tree.lines().count(), 13, "{tree}");
            assert!(tree.contains("fixed(Fixed) [2 usages"), "{tree}");
            assert!(tree.contains("mark(Mark) [filePath="), "{tree}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn inherited_interface_overrides_are_more_specific_even_on_the_longer_path() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Tree.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-sdk-selection/Tree.java"),
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for (method, expected) in [
        ("Uses.dual", "Mid"),
        ("Uses.rev", "Mid"),
        ("Uses.root", "Origin"),
        ("Mixed.plain", "Abstract"),
        ("Mixed.same", "Abstract"),
    ] {
        let tree = calls(
            &e,
            &format!("sample.Tree.{method}"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        assert_eq!(tree.lines().count(), 2, "{tree}");
        assert!(
            tree.contains(&format!("sample.Tree.{expected}.amount()")),
            "{tree}"
        );
    }
    let tree = calls(&e, "sample.Tree.Mid.amount", IN, json!({"depth":1})).await?;
    assert!(tree.contains("dual(Dual<Integer>) [2 usages"), "{tree}");
    Ok(())
}
