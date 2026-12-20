//! Call provider behavior at Java 8 interfaces, cycles and paging boundaries.
use super::{Arc, Config, Engine, IN, OUT, Result, calls, fs, json};

fn graph() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Jobs.java"),
        r#"package graph;
interface Task { String run(String value); }
class Base implements Task {
    public String run(String value){return "B" + value;}
}
class Child extends Base {
    public String run(String value){return super.run(value) + "!";}
}
class Jobs {
    String dispatch(Task task, String value){return task.run(value);}
    String outer(Task task){return dispatch(task, "ok");}
    String again(Task task, int n){return n>0 ? again(task, n-1) : outer(task);}
    String start(){return again(new Child(),1);}
}
"#,
    )?;
    let e = Engine::new(&[root.path().to_owned()], Config::default())?;
    Ok((root, e))
}

#[tokio::test]
async fn multi_argument_tree_paths_round_trip_with_exact_spacing() -> Result<()> {
    let (_dir, e) = graph()?;
    let first = calls(&e, "graph.Jobs.outer", OUT, json!({"depth":1})).await?;
    assert!(first.contains(r#"dispatch(Task, String) [filePath="Jobs.java", treePath=["graph.Jobs.dispatch(Task, String)"]"#),"{first}");
    let path = ["graph.Jobs.dispatch(Task, String)"];
    let page = calls(
        &e,
        "graph.Jobs.outer",
        OUT,
        json!({"treePath":path,"depth":1}),
    )
    .await?;
    assert!(page.contains("graph.Task.run(String)"), "{page}");
    Ok(())
}

#[tokio::test]
async fn super_invocations_on_a_subclass_do_not_redispatch_to_their_own_override() -> Result<()> {
    let (_dir, e) = graph()?;
    let callers = calls(&e, "graph.Child.run", IN, json!({"depth":1})).await?;
    assert!(
        callers.contains("graph.Jobs.dispatch") && !callers.contains("graph.Child.run"),
        "{callers}"
    );
    let base = calls(&e, "graph.Base.run", IN, json!({"depth":1})).await?;
    assert!(
        base.contains("graph.Child.run") && base.contains("2 usages"),
        "{base}"
    );
    let tree = calls(&e, "graph.Child.run", OUT, json!({"depth":4})).await?;
    assert!(
        tree.contains("graph.Base.run") && !tree.contains("graph.Child.run"),
        "{tree}"
    );
    Ok(())
}

#[tokio::test]
async fn recursive_calls_keep_non_recursive_branches_and_terminate_at_an_incoming_cycle()
-> Result<()> {
    let (_dir, e) = graph()?;
    let tree = calls(&e, "graph.Jobs.again", OUT, json!({"depth":4})).await?;
    assert!(
        tree.contains(r#"["graph.Jobs.again(Task, int)","graph.Jobs.outer(Task)"]"#),
        "{tree}"
    );
    assert!(
        !tree.contains(r#"["graph.Jobs.again(Task, int)","graph.Jobs.again(Task, int)"]"#),
        "{tree}"
    );
    let callers = calls(&e, "graph.Jobs.again", IN, json!({"depth":6})).await?;
    assert!(
        callers.contains("├─ again(Task, int)")
            && callers.contains("└─ start()")
            && callers.lines().count() == 3,
        "{callers}"
    );
    Ok(())
}

#[tokio::test]
async fn unbound_method_references_search_the_resolved_declaration_without_a_value_receiver()
-> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Calls.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-qualified/Calls.java"),
    )?;
    let e = Engine::new(&[root.path().to_owned()], Config::default())?;
    for (target, count) in [
        ("Target.describe", 9),
        ("Custom.describe", 7),
        ("Root.describe", 16),
        ("Other.describe", 1),
        ("Impl.name", 4),
        ("Top.name", 6),
    ] {
        let tree = calls(
            &e,
            &format!("view.{target}"),
            IN,
            json!({"depth":1,"maxChildren":100}),
        )
        .await?;
        assert_eq!(tree.lines().count(), count + 1, "{tree}");
        if target == "Impl.name" {
            assert!(tree.contains("view.Calls.typeInterface()"), "{tree}");
            assert!(
                !tree.contains("boundInterface(") && !tree.contains("callInterface("),
                "{tree}"
            );
        }
        if matches!(target, "Target.describe" | "Custom.describe") {
            for member in [
                "view.Calls.type()",
                "view.Calls.parentType()",
                "view.Sibling.whenBuilt",
                "view.Sibling.inside()",
            ] {
                assert!(tree.contains(member), "{member} {tree}");
            }
            for member in [
                "bound(Sibling)",
                "normal(Sibling)",
                "shadow(Sibling)",
                "onThis()",
                "inLambda()",
                "alien()",
            ] {
                assert!(!tree.contains(member), "{member} {tree}");
            }
        }
    }
    Ok(())
}

#[tokio::test]
async fn record_component_fields_use_the_receiver_binding_and_preserve_local_shadowing()
-> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Calls.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-record/Calls.java"),
    )?;
    let e = Engine::new(&[root.path().to_owned()], Config::default())?;
    for (name, to) in [
        ("Box.inside", "Root"),
        ("Box.qualified", "Root"),
        ("Box.shadow", "Other"),
        ("Box.read", "Child"),
        ("Box.Nested.check", "Root"),
    ] {
        let tree = calls(&e, &format!("chain.{name}"), OUT, json!({"depth":1})).await?;
        assert_eq!(tree.lines().count(), 2, "{tree}");
        assert!(tree.contains(&format!("chain.{to}.sum()")), "{tree}");
    }
    for name in ["Root", "Child", "Other"] {
        let tree = calls(&e, &format!("chain.{name}.sum"), IN, json!({"depth":1})).await?;
        assert_eq!(
            tree.lines().count(),
            if name == "Other" { 2 } else { 7 },
            "{tree}"
        );
        assert_eq!(
            tree.contains("chain.Box.shadow(Other)"),
            name == "Other",
            "{tree}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn implicit_record_accessor_is_a_navigable_leaf_not_a_constructor() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Calls.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-record/Calls.java"),
    )?;
    let e = Engine::new(&[root.path().to_owned()], Config::default())?;
    for name in ["chain.Outside.read", "chain.Box.accessor"] {
        let tree = calls(&e, name, OUT, json!({"depth":2})).await?;
        assert!(
            tree.contains(r#"├─ item() [filePath="Calls.java", treePath=["item()"]]"#),
            "{tree}"
        );
        let leaf = calls(&e, name, OUT, json!({"depth":1,"treePath":["item()"]})).await?;
        assert_eq!(
            leaf,
            r#"└─ item() [filePath="Calls.java", treePath=["item()"]]"#
        );
    }
    let err = calls(&e, "chain.Box.item", OUT, json!({"depth":1}))
        .await
        .unwrap_err();
    assert!(
        err.to_string().starts_with("No callable symbol found"),
        "{err}"
    );
    Ok(())
}
