use rivo_core::{Budget, Change, Project};
use std::{
    fs,
    sync::{Arc, Barrier},
};

#[test]
fn compare_before_write_across_an_entire_batch() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let p = Project::open(root)?;
    let budget = Budget::seconds(5);
    let additions = [
        Change::new("a", None, Some("first")),
        Change::new("deep/b", None, Some("second")),
    ];
    p.commit(&additions, &budget)?;
    assert!(p.commit(&additions, &budget).is_err());
    let changes = [
        Change::new("a", Some("first"), Some("updated")),
        Change::new("deep/b", Some("second"), None),
    ];
    fs::write(root.join("deep/b"), "external")?;
    assert!(p.commit(&changes, &budget).is_err());
    assert_eq!(p.text("a")?, "first");
    assert_eq!(p.text("deep/b")?, "external");
    fs::write(root.join("deep/b"), "second")?;
    p.commit(&changes, &budget)?;
    assert_eq!(p.text("a")?, "updated");
    assert!(!root.join("deep/b").exists());
    assert!(
        p.commit(&[Change::new("../x", None, Some("bad"))], &budget)
            .is_err()
    );
    assert!(
        p.commit(&[Change::new(".git/config", None, Some("bad"))], &budget)
            .is_err()
    );
    Ok(())
}

#[test]
fn independently_opened_projects_do_not_overwrite_competing_updates() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("shared"), "original")?;
    let barrier = Arc::new(Barrier::new(8));
    let mut writers = Vec::new();
    for i in 0..8 {
        let p = Project::open(dir.path())?;
        let barrier = barrier.clone();
        writers.push(std::thread::spawn(move || {
            barrier.wait();
            p.commit(
                &[Change::new(
                    "shared",
                    Some("original"),
                    Some(&i.to_string()),
                )],
                &Budget::seconds(3),
            )
        }));
    }
    assert_eq!(
        writers
            .into_iter()
            .map(|w| w.join().unwrap())
            .filter(Result::is_ok)
            .count(),
        1
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn edits_do_not_follow_links_or_change_permissions() -> anyhow::Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("proj");
    fs::create_dir(&root)?;
    symlink(dir.path(), root.join("escape"))?;
    let p = Project::open(&root)?;
    assert!(
        p.commit(
            &[Change::new("escape/write", None, Some("no"))],
            &Budget::seconds(1)
        )
        .is_err()
    );
    assert!(!dir.path().join("write").exists());
    let exec = root.join("exec");
    fs::write(&exec, "exit 1")?;
    fs::set_permissions(&exec, fs::Permissions::from_mode(0o750))?;
    p.commit(
        &[Change::new("exec", Some("exit 1"), Some("exit 0"))],
        &Budget::seconds(1),
    )?;
    assert_eq!(exec.metadata()?.permissions().mode() & 0o777, 0o750);
    Ok(())
}

#[test]
fn binary_exports_never_replace_existing_paths_even_when_concurrent() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let p = Project::open(dir.path())?;
    fs::write(dir.path().join("data.xlsx"), b"existing")?;
    let budget = Budget::seconds(5);
    for name in ["../outside", "sub/path", "file.csv", "..", "", r"sub\path"] {
        assert!(p.create_export(name, "xlsx", b"x", &budget).is_err());
    }
    let barrier = Arc::new(Barrier::new(4));
    let mut threads = Vec::new();
    for i in 0..4 {
        let p = p.clone();
        let b = barrier.clone();
        threads.push(std::thread::spawn(move || {
            b.wait();
            p.create_export("data", "xlsx", &[0, i, 255], &Budget::seconds(3))
        }));
    }
    let mut paths = std::collections::BTreeSet::new();
    for (i, thread) in threads.into_iter().enumerate() {
        let p = thread.join().unwrap()?;
        assert_eq!(fs::read(&p)?, [0, i as u8, 255]);
        assert!(paths.insert(p));
    }
    assert_eq!(fs::read(dir.path().join("data.xlsx"))?, b"existing");
    assert!(paths.contains(&dir.path().join("data_v4.xlsx")));
    assert_eq!(fs::read_dir(dir.path())?.count(), 5);
    Ok(())
}
