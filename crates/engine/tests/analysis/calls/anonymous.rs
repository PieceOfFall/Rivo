//! The anonymous implementation has an identity for binding. Its methods
//! are not methods declared by the lexically enclosing class.
use super::*;

fn callbacks() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Queue.java"),
        include_str!("../../../../../tests/fixtures/jvm/Queue.java"),
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    Ok((dir, e))
}

#[tokio::test]
async fn anonymous_methods_are_not_owner_members_or_short_name_candidates() -> Result<()> {
    let (_root, e) = callbacks()?;
    for q in [
        "callbacks.Queue.accept",
        "callbacks.Queue.logOnlyHere",
        "callbacks.logOnlyHere",
        "callbacks.Queue.first.accept",
        "callbacks.Phase.TWO.report",
        "callbacks.Queue.localOnly",
    ] {
        let error = calls(&e, q, OUT, json!({"depth":0}))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.starts_with("No callable symbol"), "{q}: {error}");
    }
    let unique = calls(&e, "callbacks.accept", OUT, json!({"depth":0})).await?;
    assert!(unique.starts_with("└─ + accept(int)"), "{unique}");
    Ok(())
}

#[tokio::test]
async fn swing_accept_enters_the_short_pattern_on_modern_desktop_sdks() -> Result<()> {
    let (_root, e) = callbacks()?;
    let swing = rivo_toolchain::jdk::java_home().is_some_and(|home| {
        home.join("jmods/java.desktop.jmod").is_file()
            || (home.join("lib/modules").is_file()
                && fs::read_to_string(home.join("release"))
                    .is_ok_and(|s| s.split([' ', '"']).any(|item| item == "java.desktop")))
    });
    for direction in [IN, OUT] {
        let name = "callbacks.Action.accept";
        let result = calls(&e, name, direction, json!({"depth":1})).await;
        if swing {
            let error = result.unwrap_err().to_string();
            let options = error
                .lines()
                .filter_map(|line| line.strip_prefix("  symbolFqn: "))
                .collect::<Vec<_>>();
            assert_eq!(
                options,
                [
                    "callbacks.Action.accept(int)",
                    "javax.swing.Action.accept(Object)"
                ],
                "{error}"
            );
        } else {
            let exact = calls(
                &e,
                "callbacks.Action.accept(int)",
                direction,
                json!({"depth":1}),
            )
            .await?;
            assert_eq!(result?, exact);
        }
    }
    Ok(())
}

#[tokio::test]
async fn anonymous_siblings_have_distinct_bindings_and_shared_idea_tree_paths() -> Result<()> {
    let (_root, e) = callbacks()?;
    let outgoing = calls(&e, "callbacks.Action.accept(int)", OUT, json!({"depth":1})).await?;
    for (count, ty) in [(4, "Action"), (2, "Phase")] {
        assert!(
            outgoing.contains(&format!(
                "{count} usages, filePath=\"Queue.java\", treePath=[\"anonymous {ty}.accept(int)\"]"
            )),
            "{outgoing}"
        );
    }
    assert_eq!(outgoing.lines().count(), 3, "{outgoing}");
    let incoming = calls(&e, "callbacks.Queue.record", IN, json!({"depth":1})).await?;
    assert!(
        incoming.contains(
            "2 usages, filePath=\"Queue.java\", treePath=[\"anonymous Action.accept(int)\"]"
        ),
        "{incoming}"
    );
    for method in [
        "anonymous Action.logOnlyHere(int)",
        "anonymous Phase.accept(int)",
        "callbacks.Queue.deferred()",
    ] {
        assert!(incoming.contains(method), "{incoming}");
    }
    Ok(())
}

#[tokio::test]
async fn strict_outgoing_tree_includes_anonymous_callbacks_and_binds_chained_calls() -> Result<()> {
    let (_root, e) = callbacks()?;
    for (method, paths) in [
        (
            "dispatch",
            vec!["callbacks.Action.accept(int)", "callbacks.Queue.flush(int)"],
        ),
        (
            "direct",
            vec![
                "anonymous Action.accept(int)",
                "anonymous Action.localOnly()",
                "callbacks.Queue.record(int)",
            ],
        ),
    ] {
        let out = calls(
            &e,
            &format!("callbacks.Queue.{method}"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        for path in &paths {
            assert!(out.contains(path), "{path}: {out}");
        }
        assert_eq!(out.lines().count(), paths.len() + 1, "{out}");
    }
    Ok(())
}

#[tokio::test]
async fn anonymous_lookups_distinguish_an_exact_outer_signature_and_a_base_type() -> Result<()> {
    let (_root, e) = callbacks()?;
    for (name, callee) in [
        ("logOnlyHere", "callbacks.Queue.record(int)"),
        ("logOnlyHer", "callbacks.Queue.record(int)"),
        (
            "callbacks.Queue.logOnlyHere(int)",
            "callbacks.Queue.record(int)",
        ),
        (
            "callbacks.Action.logOnlyHere",
            "callbacks.Queue.record(int)",
        ),
        (
            "callbacks.Queue.localOnly()",
            "anonymous Action.accept(int)",
        ),
        (
            "callbacks.Queue.accept(int)",
            "anonymous Action.logOnlyHere(int)",
        ),
        ("callbacks.Phase.report", "callbacks.Queue.flush(int)"),
        ("callbacks.Phase.report(int)", "callbacks.Queue.flush(int)"),
    ] {
        let tree = calls(&e, name, OUT, json!({"depth":1})).await?;
        assert!(tree.contains(callee), "{name}: {tree}");
    }
    for wrong in [
        "callbacks.Queue.localOn",
        "Queue.logOnlyHere(int)",
        "callbacks.Action.logOnlyHere(int)",
        "other.Queue.accept(int)",
    ] {
        let error = calls(&e, wrong, OUT, json!({"depth":1}))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.starts_with("No callable"), "{wrong}: {error}");
    }
    Ok(())
}

#[tokio::test]
async fn anonymous_identifiers_do_not_appear_as_searchable_source_tokens() -> Result<()> {
    let (_root, e) = callbacks()?;
    for query in ["anonymous", "logOnlyHere", "report", "accept"] {
        let result = e
            .call("search_symbol", json!({"q":query}), Default::default())
            .await?;
        assert!(
            !result.to_string().contains("anonymous@"),
            "{query}: {result}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn static_initializer_callers_are_types_and_not_implicit_constructors() -> Result<()> {
    let (_root, e) = callbacks()?;
    let tree = calls(&e, "callbacks.Action.accept(int)", IN, json!({"depth":2})).await?;
    assert!(
        tree.contains("Queue [filePath=\"Queue.java\", treePath=[\"callbacks.Queue\"]]"),
        "{tree}"
    );
    assert!(tree.contains("anonymous Action.localOnly()"), "{tree}");
    Ok(())
}

#[tokio::test]
async fn incoming_anonymous_paths_include_implicit_calls_in_sibling_callbacks() -> Result<()> {
    let (_root, e) = callbacks()?;
    for (method, depth) in [
        ("callbacks.Queue.accept(int)", 1),
        ("callbacks.Queue.record", 2),
        ("callbacks.Queue.flush", 2),
    ] {
        let tree = calls(&e, method, IN, json!({"depth":depth})).await?;
        assert_eq!(
            tree.matches("anonymous Action.localOnly()").count(),
            1,
            "{tree}"
        );
        assert!(
            !tree.contains("anonymous Phase.accept(int)\",\"anonymous Action.localOnly()"),
            "{tree}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn unnamed_anonymous_headers_have_no_incoming_node_but_their_calls_remain_outgoing()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Holder.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-receivers/Holder.java"),
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for class in ["Holder", "Delegate"] {
        let tree = calls(&e, &format!("check.{class}.read"), IN, json!({"depth":1})).await?;
        assert_eq!(tree.lines().count(), 5, "{tree}");
        for path in [
            "check.Holder.simple()",
            "check.Holder.lexical()",
            "anonymous Event.local",
            "anonymous Event.tick()",
        ] {
            assert!(tree.contains(path), "{tree}");
        }
        assert!(tree.contains("tick() [5 usages"), "{tree}");
        let field = calls(&e, &format!("check.{class}.length"), IN, json!({"depth":1})).await?;
        assert_eq!(field.lines().count(), 1, "{field}");
    }
    for (method, count) in [
        ("nested", 1),
        ("mixed", 3),
        ("qualified", 2),
        ("inside", 3),
        ("alsoInside", 2),
    ] {
        let tree = calls(
            &e,
            &format!("check.Holder.{method}"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        assert_eq!(tree.lines().count(), 3, "{tree}");
        let line = tree
            .lines()
            .find(|s| s.contains("check.Holder.read()"))
            .unwrap_or("");
        let expected = if count == 1 {
            "[filePath=".to_owned()
        } else {
            format!("[{count} usages,")
        };
        assert!(line.contains(&expected), "{tree}");
    }
    Ok(())
}

#[tokio::test]
async fn nested_constructor_arguments_belong_to_the_closest_named_or_anonymous_class() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Holder.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-receivers/Wrapper.java"),
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for (name, paths) in [
        (
            "Holder.signal",
            &[
                "check.Holder.K",
                "anonymous Wrapper.action()",
                "check.Holder.ordinary()",
                "anonymous Wrapper.part",
                "check.Holder.plain()",
                "check.Holder.sequential()",
            ][..],
        ),
        (
            "Wrapper.Wrapper(int)",
            &["anonymous Wrapper.action()", "check.Holder.plain()"][..],
        ),
        (
            "Outer.Outer(Wrapper, int)",
            &["check.Holder.ordinary()"][..],
        ),
    ] {
        let tree = calls(&e, &format!("check.{name}"), IN, json!({"depth":1})).await?;
        assert_eq!(tree.lines().count(), paths.len() + 1, "{tree}");
        for path in paths {
            assert!(tree.contains(path), "{tree}");
        }
        assert_eq!(
            tree.matches("usages").count(),
            usize::from(name == "Holder.signal"),
            "{tree}"
        );
    }
    for method in ["nested", "ordinary"] {
        let tree = calls(
            &e,
            &format!("check.Holder.{method}"),
            OUT,
            json!({"depth":1}),
        )
        .await?;
        for label in ["Outer(Wrapper, int)", "Wrapper(int)", "signal() [2 usages"] {
            assert!(tree.contains(label), "{tree}");
        }
    }
    Ok(())
}

#[tokio::test]
async fn nested_local_classes_contribute_methods_constructors_and_initializer_calls() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Holder.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-local-classes/Holder.java"),
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for (name, paths, count) in [
        ("implicit", &["Worker.Worker()", "Worker.read()"][..], 1),
        (
            "explicit",
            &["WithCtor.WithCtor(int)", "WithCtor.read()"][..],
            3,
        ),
        ("unused", &[][..], 1),
        ("inside", &["In.In()", "In.run()"][..], 4),
        (
            "block",
            &["Child.Child()", "Child.run()", "Parent.run()"][..],
            2,
        ),
        (
            "mixed",
            &["Defined.Defined()", "anonymous Defined.hit()"][..],
            2,
        ),
    ] {
        let tree = calls(&e, &format!("check.Holder.{name}"), OUT, json!({"depth":1})).await?;
        assert_eq!(tree.lines().count(), paths.len() + 2, "{tree}");
        for sig in paths {
            assert!(tree.contains(sig), "{tree}");
        }
        let value = tree
            .lines()
            .find(|line| line.contains("check.Holder.value()"))
            .unwrap_or("");
        if count > 1 {
            assert!(value.contains(&format!("[{count} usages,")), "{tree}");
        } else {
            assert!(value.contains("[filePath="), "{tree}");
        }
    }
    let tree = calls(&e, "check.Holder.value", IN, json!({"depth":1})).await?;
    for sig in [
        "inside().In",
        "WithCtor.WithCtor(int)",
        "Nested.other()",
        "In.field",
        "check.Holder.same(Date)",
    ] {
        assert!(tree.contains(sig), "{tree}");
    }
    assert!(tree.contains("same(Date) [3 usages"), "{tree}");
    let both = calls(&e, "check.Holder.both", OUT, json!({"depth":1})).await?;
    assert_eq!(both.lines().count(), 2, "{both}");
    assert!(both.contains("same(Date) [2 usages"), "{both}");
    Ok(())
}

#[tokio::test]
async fn local_class_initializer_paths_preserve_their_immediate_parent_signature() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Upper.java"),
        include_str!("../../../../../tests/fixtures/navigation/call-local-classes/Upper.java"),
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    let tree = calls(&e, "check.Upper.target", IN, json!({"depth":1})).await?;
    let expected = [
        "Explicit.Explicit(int)",
        "enter(int, String).First",
        "overloaded(float).Part",
        "overloaded(int).Part",
        "First.Second",
        "Second.read()",
        "check.Upper.Nested.read()",
        "Member.value()",
        "Second.y",
    ];
    assert_eq!(tree.lines().count(), expected.len() + 1, "{tree}");
    for (row, label) in
        tree.lines()
            .skip(1)
            .zip(["Explicit(int)", "First", "Part", "Part", "Second"])
    {
        assert!(row.contains(&format!("+ {label} [")), "{tree}");
    }
    for sig in expected {
        assert!(tree.contains(&format!("\"{sig}\"")), "{tree}");
    }
    let tree = calls(&e, "check.Upper.enter", OUT, json!({"depth":1})).await?;
    for sig in [
        "First.First()",
        "Second.Second()",
        "Second.read()",
        "First.value()",
        "check.Upper.target()",
    ] {
        assert!(tree.contains(sig), "{tree}");
    }
    assert!(tree.contains("target() [4 usages"), "{tree}");
    Ok(())
}
