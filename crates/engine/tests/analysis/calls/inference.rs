//! Resolve a second selection against the substituted return type of the
//! first call. The library and the call site can use different imports.
use super::{Arc, Config, Engine, IN, OUT, Result, calls, fs, json};

fn project(folder: &str, name: &str) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    let input = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/navigation/call-inference")
        .join(folder);
    for f in [name, "User.java"] {
        fs::copy(input.join(f), root.path().join(f))?;
    }
    let e = Engine::new(&[root.path().into()], Config::default())?;
    Ok((root, e))
}

#[tokio::test]
async fn a_generic_factory_and_a_typed_local_bind_the_same_inherited_methods() -> Result<()> {
    let (_root, e) = project("chains", "Chains.java")?;
    for caller in [
        "local",
        "simple",
        "alpha",
        "beta",
        "gamma",
        "direct",
        "typed",
        "infer",
        "stat",
        "qualified",
        "outer",
        "broken",
        "delta",
        "parent",
    ] {
        let tree = calls(&e, &format!("check.User.{caller}"), OUT, json!({"depth":1})).await?;
        for symbol in ["Stage.supply(T)", "Stage.result()"] {
            assert!(tree.contains(symbol), "{caller} {symbol} {tree}");
        }
        assert_eq!(tree.contains("[2 usages,"), caller == "broken", "{tree}");
    }
    Ok(())
}

#[tokio::test]
async fn incoming_uses_distinguish_factories_with_same_named_nested_classes() -> Result<()> {
    let (_root, e) = project("chains", "Chains.java")?;
    for method in ["supply", "result"] {
        let tree = calls(
            &e,
            &format!("check.Chains.Root.Stage.{method}"),
            IN,
            json!({"depth":1,"maxChildren":40}),
        )
        .await?;
        assert_eq!(tree.lines().count(), 15, "{tree}");
        assert_eq!(tree.contains("[2 usages,"), method == "supply", "{tree}");
    }
    let tree = calls(
        &e,
        "check.Chains.Alpha.begin",
        IN,
        json!({"depth":1,"maxChildren":40}),
    )
    .await?;
    assert_eq!(tree.lines().count(), 9, "{tree}");
    for method in [
        "alpha",
        "broken",
        "infer",
        "local",
        "outer",
        "qualified",
        "stat",
        "typed",
    ] {
        assert!(tree.contains(&format!("User.{method}(")), "{tree}");
    }
    Ok(())
}

#[tokio::test]
async fn explicit_type_arguments_belong_to_the_invocation_site() -> Result<()> {
    let (_root, e) = project("factory", "Factory.java")?;
    let incoming = calls(
        &e,
        "check.Factory.Child.child",
        IN,
        json!({"depth":1,"maxChildren":50}),
    )
    .await?;
    for name in [
        "array",
        "bounded",
        "cast",
        "dependent",
        "direct",
        "explicit",
        "inferred",
        "inherited",
        "nested",
        "repeated",
        "shadow",
        "shadowInfer",
        "upperGet",
    ] {
        assert!(
            incoming.contains(&format!("User.{name}(")),
            "{name} {incoming}"
        );
    }
    assert_eq!(incoming.lines().count(), 14, "{incoming}");
    assert_eq!(incoming.matches("[2 usages,").count(), 1, "{incoming}");
    for call in ["repeated", "shadow"] {
        let tree = calls(&e, &format!("check.User.{call}"), OUT, json!({"depth":1})).await?;
        assert!(
            tree.contains("Child.child()") && tree.contains("Other.other()"),
            "{tree}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn unconstrained_receivers_use_declared_upper_bounds_and_intersections() -> Result<()> {
    let (_root, e) = project("factory", "Factory.java")?;
    let tree = calls(
        &e,
        "check.Factory.Parent.base",
        IN,
        json!({"depth":1,"maxChildren":50}),
    )
    .await?;
    assert_eq!(tree.lines().count(), 9, "{tree}");
    for name in [
        "explicit",
        "inferArray",
        "intersection",
        "limited",
        "narrowed",
        "stat",
        "upper",
        "upperNull",
    ] {
        assert!(tree.contains(&format!("User.{name}(")), "{tree}");
    }
    let needs = calls(&e, "check.Factory.Needs.needs", IN, json!({"depth":1})).await?;
    assert_eq!(needs.lines().count(), 3, "{needs}");
    assert!(
        needs.contains("User.fixed(") && needs.contains("User.intersection("),
        "{needs}"
    );
    Ok(())
}

#[tokio::test]
async fn captures_preserve_declared_bounds_and_do_not_narrow_to_written_values() -> Result<()> {
    let (_root, e) = project("capture", "Chain.java")?;
    let incoming =
        |symbol: &'static str| calls(&e, symbol, IN, json!({"depth":1,"maxChildren":50}));
    let parent = incoming("check.Chain.Parent.base").await?;
    assert_eq!(parent.lines().count(), 9, "{parent}");
    for name in [
        "baseOnly",
        "forward",
        "lower",
        "nullBound",
        "typed",
        "upper",
        "varRead",
        "varUpper",
    ] {
        assert!(parent.contains(&format!("User.{name}(")), "{parent}");
    }
    let child = incoming("check.Chain.Child.child").await?;
    assert_eq!(child.lines().count(), 11, "{child}");
    for name in [
        "array",
        "chain",
        "fixed",
        "narrower",
        "nullChild",
        "object",
        "pair",
        "raw",
        "ref",
        "type",
    ] {
        assert!(child.contains(&format!("User.{name}(")), "{child}");
    }
    let other = incoming("check.Chain.Side.side").await?;
    assert_eq!(other.lines().count(), 3, "{other}");
    assert!(
        other.contains("User.overload(") && other.contains("User.pair("),
        "{other}"
    );
    Ok(())
}

#[tokio::test]
async fn argument_inference_projects_onto_the_declared_supertype_before_binding_variables()
-> Result<()> {
    let (_root, e) = project("typechains", "TypeChains.java")?;
    for (name, owner) in [
        ("list", "First"),
        ("abstractList", "First"),
        ("collection", "Second"),
        ("wildcard", "First"),
        ("general", "All"),
        ("explicit", "All"),
    ] {
        let tree = calls(&e, &format!("check.User.{name}"), OUT, json!({"depth":1})).await?;
        assert!(
            tree.contains(&format!("TypeChains.{owner}.touch(")),
            "{tree}"
        );
        assert_eq!(tree.matches(".touch(").count(), 1, "{tree}");
    }
    for (target, names) in [
        (
            "First.first",
            &["derived", "hash", "loose", "map", "nested", "upper"][..],
        ),
        ("Second.second", &["map", "opposite"][..]),
    ] {
        let incoming = calls(
            &e,
            &format!("check.TypeChains.{target}"),
            IN,
            json!({"depth":1}),
        )
        .await?;
        assert_eq!(incoming.lines().count(), names.len() + 1, "{incoming}");
        for name in names {
            assert!(incoming.contains(&format!("User.{name}(")), "{incoming}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn generic_ancestors_keep_distinct_arguments_and_follow_edits_in_another_file() -> Result<()>
{
    let (root, e) = project("typechains", "TypeChains.java")?;
    let path = root.path().join("TypeChains.java");
    let original = fs::read_to_string(&path)?;
    fs::write(
        root.path().join("User.java"),
        r#"package check;
import check.TypeChains.*;
import static check.TypeChains.one;
class User {
    void through(Items<First> items){one(items).touch();}
    void other(Items<Second> items){one(items).touch();}
}"#,
    )?;
    for (parameter, owner) in [("I", "First"), ("Second", "Second"), ("I", "First")] {
        fs::write(
            &path,
            original.replace("Iterable<I>", &format!("Iterable<{parameter}>")),
        )?;
        for (method, expected) in [("through", owner), ("other", "Second"), ("through", owner)] {
            let query = format!("check.User.{method}");
            let tree = calls(&e, &query, OUT, json!({"depth":1})).await?;
            assert!(
                tree.contains(&format!("TypeChains.{expected}.touch(")),
                "{tree}"
            );
            assert_eq!(tree.matches(".touch(").count(), 1, "{tree}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn on_demand_imports_merge_the_same_type_but_keep_distinct_owners_ambiguous() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/navigation/call-inference/stars");
    for entry in fs::read_dir(dir)? {
        let file = entry?;
        fs::copy(file.path(), root.path().join(file.file_name()))?;
    }
    let e = Engine::new(&[root.path().into()], Config::default())?;
    for (name, owner) in [
        ("Double", Some("Left")),
        ("Reverse", Some("Left")),
        ("Both", None),
        ("Explicit", Some("Right")),
    ] {
        let tree = calls(&e, &format!("check.{name}.invoke"), OUT, json!({"depth":1})).await?;
        assert!(tree.contains("Left.Item.action()"), "{tree}");
        if let Some(owner) = owner {
            assert!(tree.contains(&format!("{owner}.Inner.act()")), "{tree}");
        }
        assert_eq!(
            tree.matches(".act(").count(),
            usize::from(owner.is_some()),
            "{tree}"
        );
    }
    Ok(())
}
