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
