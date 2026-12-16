//! File state matters as much as the MCP patch result.
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

fn fixture(enhanced: bool) -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("known.txt"),
        "start\n    tagged\nbody\nend",
    )?;
    let engine = Engine::new(
        &[root.path().to_owned()],
        Config {
            profile: Profile::Development,
            enhanced,
            ..Config::default()
        },
    )?;
    Ok((root, engine))
}

fn patch(body: &str) -> Value {
    json!({"input":format!("*** Begin Patch\n{body}\n*** End Patch")})
}

#[tokio::test]
async fn strict_patch_evaluates_each_operation_against_the_previous_success() -> Result<()> {
    let (root, e) = fixture(false)?;
    let apply = |args| e.call("apply_patch", args, Default::default());
    let result = apply(patch("*** Update File: known.txt\n@@\n-body\n+changed\n@@\n-absent\n+no\n*** Add File: dir/new.txt\n+accepted\n*** Delete File: missing.txt\n*** Add File: dir/new.txt\n+duplicate")).await?;
    assert_eq!(
        result,
        "1 out of 4 operations applied. 3 operations failed to be applied due to errors:\nknown.txt: Hunk context not found\nmissing.txt: File not found: missing.txt\ndir/new.txt: File already exists: dir/new.txt"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("known.txt"))?,
        "start\n    tagged\nbody\nend"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("dir/new.txt"))?,
        "accepted\n"
    );
    let result = apply(patch("*** Delete File: dir/new.txt\n*** Add File: dir/new.txt\n+again\n*** Update File: dir/new.txt\n*** Move to: dir/done.txt\n@@\n-again\n+done\n*** Update File: dir/done.txt\n@@\n+tail")).await?;
    assert_eq!(result, "4 out of 4 operations applied.");
    assert!(!root.path().join("dir/new.txt").exists());
    assert_eq!(
        fs::read_to_string(root.path().join("dir/done.txt"))?,
        "done\ntail\n"
    );
    assert_eq!(
        apply(patch(
            "*** Update File: dir/done.txt\n*** Move to: known.txt\n@@\n-tail\n+stop"
        ))
        .await?,
        "0 out of 1 operations applied. 1 operations failed to be applied due to errors:\ndir/done.txt: File already exists: known.txt"
    );
    assert_eq!(
        fs::read_to_string(root.path().join("dir/done.txt"))?,
        "done\ntail\n"
    );
    Ok(())
}

#[tokio::test]
async fn strict_patch_handles_pair_hunks_java_indentation_and_input_precedence() -> Result<()> {
    let (root, e) = fixture(false)?;
    let apply = |args| e.call("apply_patch", args, Default::default());
    for body in [
        "@@\nstart\n@@\nopening",
        "@@\n-tagged\n+  new",
        "@@ opening\n-body\n+result",
        "@@\n-end\n+closing\n*** End of File",
    ] {
        let mut args = patch(&format!("*** Update File: known.txt\n{body}"));
        args["patch"] = "alternate".into();
        assert_eq!(apply(args).await?, "1 out of 1 operations applied.");
    }
    assert_eq!(
        fs::read_to_string(root.path().join("known.txt"))?,
        "opening\n  new\nresult\nclosing"
    );
    assert_eq!(
        apply(json!({"patch":"--- a/known.txt\n+++ b/known.txt\n@@ -1 +1 @@\n-opening\n+start"}))
            .await?,
        "1 out of 1 operations applied."
    );
    assert_eq!(
        fs::read_to_string(root.path().join("known.txt"))?,
        "start\n  new\nresult\nclosing"
    );
    Ok(())
}

#[tokio::test]
async fn invalid_patch_is_rejected_before_any_file_is_changed() -> Result<()> {
    let (root, e) = fixture(false)?;
    let apply = |args| e.call("apply_patch", args, Default::default());
    for (args, msg) in [
        (json!({}), "input must be a non-empty string"),
        (
            json!({"input":"broken"}),
            "patch must include *** Begin Patch",
        ),
        (
            json!({"input":"*** Begin Patch\n*** Add File: first.txt\n+hello"}),
            "patch must include *** End Patch",
        ),
        (patch(""), "patch did not contain any operations"),
        (
            patch("*** Unknown Thing"),
            "Unexpected patch line: *** Unknown Thing",
        ),
        (
            patch("*** Add File: first.txt\n+ok\n*** Add File: x\nbad"),
            "Add File lines must start with +",
        ),
        (
            patch("*** Update File: known.txt"),
            "Update File requires at least one hunk",
        ),
        (
            patch("*** Update File: known.txt\n@@"),
            "Empty hunk in Update File",
        ),
        (
            patch("*** Update File: known.txt\n@@\nbad"),
            "Strict @@ pair hunk requires second @@ delimiter",
        ),
    ] {
        assert_eq!(apply(args).await.unwrap_err().to_string(), msg);
    }
    fs::write(root.path().join("repeat.txt"), "line\nline\n")?;
    for tail in [
        "*** Delete File: ../outside",
        "*** Update File: repeat.txt\n@@\n-line\n+first",
        "*** Add File: .git/config\n+bad",
    ] {
        assert!(
            apply(patch(&format!("*** Add File: first.txt\n+ok\n{tail}")))
                .await
                .is_err()
        );
        assert!(!root.path().join("first.txt").exists());
    }
    assert_eq!(
        fs::read_to_string(root.path().join("repeat.txt"))?,
        "line\nline\n"
    );
    Ok(())
}

#[tokio::test]
async fn enhanced_patch_preserves_atomic_preflight_for_a_mixed_result() -> Result<()> {
    let (root, e) = fixture(true)?;
    let args =
        patch("*** Add File: first.txt\n+ok\n*** Update File: known.txt\n@@\n-missing\n+changed");
    assert!(
        e.call("apply_patch", args, Default::default())
            .await
            .is_err()
    );
    assert!(!root.path().join("first.txt").exists());
    assert_eq!(
        fs::read_to_string(root.path().join("known.txt"))?,
        "start\n    tagged\nbody\nend"
    );
    Ok(())
}
