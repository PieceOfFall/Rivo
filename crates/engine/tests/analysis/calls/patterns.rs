//! A pattern variable and a field with the same name can be read within
//! the same expression. Assert both sets of edges through the public MCP.
use super::{Config, Engine, IN, OUT, Result, calls, fs, json};

async fn check(
    source: &str,
    methods: &[(&str, usize, usize)],
) -> Result<(tempfile::TempDir, std::sync::Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Conditions.java"), source)?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for (ty, pattern) in [("Hit", true), ("Miss", false)] {
        let tree = calls(
            &e,
            &format!("check.{ty}.test"),
            IN,
            json!({"depth":1,"maxChildren":60}),
        )
        .await?;
        for &(method, hit, miss) in methods {
            let count = if pattern { hit } else { miss };
            let needle = format!(".{method}(");
            let mut rows = tree.lines().filter(|line| line.contains(&needle));
            let entry = rows.next();
            assert!(rows.next().is_none(), "{method} in {tree}");
            if count == 0 {
                assert!(entry.is_none(), "{method} in {tree}");
            } else {
                let tag = if count == 1 {
                    "[filePath=".into()
                } else {
                    format!("[{count} usages,")
                };
                assert!(
                    entry.is_some_and(|row| row.contains(&tag)),
                    "{method} in {tree}"
                );
            }
        }
    }
    Ok((dir, e))
}

#[tokio::test]
async fn instance_of_variables_bind_by_truth_state_and_lexical_scope() -> Result<()> {
    let (_dir, e) = check(
        include_str!(
            "../../../../../tests/fixtures/navigation/call-patterns/conditions/Conditions.java"
        ),
        &[
            ("yes", 1, 0),
            ("no", 0, 1),
            ("negative", 1, 0),
            ("orElse", 1, 1),
            ("and", 1, 0),
            ("other", 0, 1),
            ("or", 1, 0),
            ("inverted", 0, 1),
            ("multi", 2, 0),
            ("nested", 2, 0),
            ("choice", 1, 1),
            ("invertChoice", 1, 1),
            ("guarded", 2, 0),
            ("prior", 1, 1),
            ("priorNegative", 0, 2),
            ("afterElse", 2, 0),
            ("block", 1, 1),
            ("loop", 1, 1),
            ("afterLoop", 1, 0),
            ("broken", 0, 1),
            ("counted", 2, 1),
            ("lambda", 1, 0),
            ("array", 1, 0),
            ("repeated", 2, 1),
            ("direct", 0, 1),
            ("whileOut", 1, 0),
        ],
    )
    .await?;
    let capture = calls(&e, "check.Hit.Entry.get", IN, json!({"depth":1})).await?;
    assert!(
        capture.contains("check.Conditions.capture(Object)"),
        "{capture}"
    );
    let tree = calls(&e, "check.Conditions.choice", OUT, json!({"depth":1})).await?;
    assert!(
        tree.contains("check.Hit.test()") && tree.contains("check.Miss.test()"),
        "{tree}"
    );
    Ok(())
}

#[tokio::test]
async fn normal_completion_and_loop_exit_targets_determine_post_statement_visibility() -> Result<()>
{
    let (_dir, _e) = check(
        include_str!("../../../../../tests/fixtures/navigation/call-patterns/flow/Conditions.java"),
        &[
            ("nestedIf", 1, 0),
            ("branch", 0, 1),
            ("nestedLoop", 1, 0),
            ("nestedSwitch", 1, 0),
            ("label", 0, 1),
            ("labelIf", 1, 0),
            ("escape", 1, 0),
            ("labelledBlock", 0, 1),
            ("infinite", 1, 0),
            ("infFor", 1, 0),
            ("sync", 1, 0),
            ("abrupt", 0, 1),
            ("caught", 0, 1),
            ("cleanup", 1, 0),
            ("field", 1, 1),
            ("task", 1, 0),
            ("twice", 2, 0),
            ("guards", 2, 1),
            ("either", 2, 1),
            ("both", 0, 3),
            ("forAfter", 1, 1),
            ("doBody", 0, 2),
            ("allCases", 1, 0),
        ],
    )
    .await?;
    Ok(())
}

#[tokio::test]
async fn pattern_scope_uses_the_if_fragment_for_catch_parameters_and_finally() -> Result<()> {
    let (_dir, _e) = check(
        include_str!(
            "../../../../../tests/fixtures/navigation/call-patterns/attempts/Conditions.java"
        ),
        &[
            ("returned", 0, 1),
            ("declared", 0, 1),
            ("rethrow", 0, 1),
            ("throwNew", 0, 1),
            ("region", 0, 1),
            ("full", 0, 1),
            ("last", 1, 0),
            ("lastExpression", 1, 0),
            ("partial", 0, 1),
            ("bothThrow", 0, 1),
            ("assignment", 0, 1),
            ("assignCatch", 0, 1),
            ("simple", 1, 0),
            ("inside", 1, 1),
        ],
    )
    .await?;
    Ok(())
}
