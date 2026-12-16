use rivo_core::{Budget, Project};
use std::fs;

#[test]
fn apply_patch_supports_multi_hunk_moves_and_atomic_failed_preflight() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::open(dir.path())?;
    let b = Budget::seconds(5);
    p.create_file("old.txt", Some("A\r\nB\r\nC\r\nD\r\n"), false, &b)?;
    p.create_file("obsolete", None, false, &b)?;
    let patch = "*** Begin Patch\n*** Add File: pkg/New.txt\n+Hello\n+World\n*** Update File: old.txt\n*** Move to: pkg/updated.txt\n@@\n A\n-B\n+BB\n@@\n-D\n+DD\n*** Delete File: obsolete\n*** End Patch\n";
    let response = p.apply_patch(patch, &b)?;
    assert_eq!(response, "3 out of 3 operations applied.");
    assert_eq!(p.text("pkg/updated.txt")?, "A\r\nBB\r\nC\r\nDD\r\n");
    assert_eq!(p.text("pkg/New.txt")?, "Hello\nWorld\n");
    assert!(!dir.path().join("old.txt").exists());
    assert!(!dir.path().join("obsolete").exists());
    let invalid = "*** Begin Patch\n*** Delete File: pkg/New.txt\n*** Update File: pkg/updated.txt\n@@\n-missing\n+changed\n*** End Patch";
    assert!(p.apply_patch(invalid, &b).is_err());
    assert_eq!(p.text("pkg/New.txt")?, "Hello\nWorld\n");
    Ok(())
}

#[test]
fn git_hunks_are_checked_and_keep_newline_flags() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::open(dir.path())?;
    let b = Budget::seconds(1);
    let diff = "diff --git a/x b/x\nnew file mode 100644\n--- /dev/null\n+++ b/x\n@@ -0,0 +1,2 @@\n+one\n+two\n\\ No newline at end of file\n";
    p.apply_patch(diff, &b)?;
    assert_eq!(p.text("x")?, "one\ntwo");
    let diff = "--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n one\n-two\n\\ No newline at end of file\n+three\n--- /dev/null\n+++ b/y\n@@ -0,0 +1 @@\n+new\n";
    p.apply_patch(diff, &b)?;
    assert_eq!(p.text("x")?, "one\nthree\n");
    assert_eq!(p.text("y")?, "new\n");
    assert!(p.apply_patch(diff, &b).is_err());
    for input in [
        "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-nope\n+foo\n",
        "*** Begin Patch\n*** Add File: ../illegal\n+no\n*** End Patch",
        "garbage",
        "*** Begin Patch\n*** Delete File: x",
    ] {
        assert!(p.apply_patch(input, &b).is_err(), "{input}");
    }
    assert_eq!(fs::read_to_string(dir.path().join("x"))?, "one\nthree\n");
    Ok(())
}

#[test]
fn ambiguous_codex_patch_does_not_silently_edit_first_match() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::open(dir.path())?;
    let b = Budget::seconds(1);
    p.create_file("A", Some("a\nx\nb\nx\n"), false, &b)?;
    assert!(
        p.apply_patch(
            "*** Begin Patch\n*** Update File: A\n@@\n-x\n+foo\n*** End Patch",
            &b
        )
        .is_err()
    );
    p.apply_patch(
        "*** Begin Patch\n*** Update File: A\n@@ b\n-x\n+foo\n*** End of File\n*** End Patch",
        &b,
    )?;
    assert_eq!(p.text("A")?, "a\nx\nb\nfoo\n");
    Ok(())
}

#[test]
fn repeated_generated_rows_have_bounded_match_time_and_overlaps_are_ambiguous() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let p = Project::open(dir.path())?;
    let before = format!("{}last\n", "same\n".repeat(65_536));
    fs::write(dir.path().join("rows"), &before)?;
    let patch = format!(
        "*** Begin Patch\n*** Update File: rows\n@@\n{}-last\n+done\n*** End Patch",
        " same\n".repeat(2048)
    );
    p.apply_patch(&patch, &Budget::seconds(2))?;
    assert_eq!(p.text("rows")?, before.replace("last", "done"));
    let ambiguous =
        "*** Begin Patch\n*** Update File: rows\n@@\n same\n-same\n+other\n*** End Patch";
    assert!(p.apply_patch(ambiguous, &Budget::seconds(2)).is_err());
    assert_eq!(p.text("rows")?, before.replace("last", "done"));
    Ok(())
}
