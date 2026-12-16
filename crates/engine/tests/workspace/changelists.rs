use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::{fs, path::Path, process::Command};

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@localhost",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .current_dir(root)
        .output()?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(out.stdout)
}

#[tokio::test]
async fn pending_modifications_follow_the_active_list_and_move_without_touching_the_index()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    git(p, &["init", "-q"])?;
    for name in ["one.txt", "two.txt", "a b.txt", "four.txt"] {
        fs::write(p.join(name), "original")?;
    }
    git(p, &["add", "."])?;
    git(p, &["commit", "-qm", "initial"])?;
    fs::write(p.join("one.txt"), "previous")?;
    let config = Config {
        profile: Profile::Development,
        ..Default::default()
    };
    let e = Engine::new(&[p.into()], config.clone())?;
    let new = e
        .call(
            "create_changelist",
            json!({"name":"  New feature ","activate":true,"comment":"local changes"}),
            Default::default(),
        )
        .await?;
    assert_eq!(new["previousActiveChangeList"], "Changes");
    assert_eq!(new["name"], "New feature");
    assert_eq!(new["created"], true);
    assert_eq!(new["isActive"], true);
    let again = e
        .call(
            "create_changelist",
            json!({"name":"New feature","activate":true}),
            Default::default(),
        )
        .await?;
    assert_eq!(again["id"], new["id"]);
    assert_eq!(again["created"], false);
    assert!(again.get("previousActiveChangeList").is_none());
    fs::write(p.join("two.txt"), "new")?;
    fs::write(p.join("a b.txt"), "modified")?;
    fs::write(p.join("untracked.txt"), "untracked")?;
    let before = git(p, &["status", "--porcelain=v1", "-z"])?;
    let page = e
        .call(
            "get_changelists",
            json!({"includeFiles":true,"maxFilesPerChangelist":1}),
            Default::default(),
        )
        .await?;
    let lists = &page["changeLists"];
    assert_eq!(lists[0]["name"], "New feature");
    assert_eq!(lists[0]["isActive"], true);
    assert_eq!(lists[1]["files"], json!(["one.txt"]), "{page}");
    assert_eq!(lists[0]["changesCount"], 2);
    assert_eq!(lists[0]["hasMoreFiles"], true);
    assert_eq!(lists[0]["comment"], "local changes");
    assert_eq!(lists[0]["files"].as_array().unwrap().len(), 1);
    let result = e
        .call(
            "move_changes_to_changelist",
            json!({"changeListName":"Refine","files":["a b.txt","four.txt","a b.txt","two.txt"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        result,
        json!({"changeListName":"Refine","movedFiles":["a b.txt","two.txt"],"filesWithoutPendingChanges":["four.txt"],"createdChangeList":true})
    );
    drop(e);
    let reopened = Engine::new(&[p.into()], config)?;
    assert!(
        reopened
            .call(
                "delete_changelist",
                json!({"name":"New feature"}),
                Default::default()
            )
            .await
            .is_err()
    );
    let result = reopened
        .call(
            "set_active_changelist",
            json!({"name":"Changes"}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["previousActiveChangeList"], "New feature");
    let result = reopened
        .call(
            "delete_changelist",
            json!({"name":"Refine"}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        result,
        json!({"name":"Refine","movedChangesCount":2,"movedTo":"Changes"})
    );
    assert_eq!(before, git(p, &["status", "--porcelain=v1", "-z"])?);
    assert!(
        reopened
            .call(
                "move_changes_to_changelist",
                json!({"changeListName":"bad","files":["four.txt"]}),
                Default::default()
            )
            .await
            .is_err()
    );
    let read = Engine::new(&[p.into()], Config::default())?;
    assert!(!read.exposed("create_changelist"));
    let page = read
        .call("get_changelists", json!({}), Default::default())
        .await?;
    assert_eq!(page["changeLists"].as_array().unwrap().len(), 2);
    assert!(page["changeLists"][0].get("files").is_none());
    assert_eq!(page["changeLists"][0]["changesCount"], 3);
    Ok(())
}

#[tokio::test]
async fn import_groups_once_and_serialize_simultaneous_clients() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    fs::create_dir(p.join(".idea"))?;
    let initial = r#"<project><component name="ChangeListManager"><list name="Session" id="abc" default="true" comment="todo"/><list id="def" name="Managed" readOnly="true"/></component></project>"#;
    fs::write(p.join(".idea/workspace.xml"), initial)?;
    let config = Config {
        profile: Profile::Development,
        ..Default::default()
    };
    let a = Engine::new(&[p.into()], config.clone())?;
    let b = Engine::new(&[p.into()], config)?;
    let (first, second) = tokio::join!(
        a.call(
            "create_changelist",
            json!({"name":"one"}),
            Default::default()
        ),
        b.call(
            "create_changelist",
            json!({"name":"two"}),
            Default::default()
        )
    );
    assert_eq!(first?["created"], true);
    assert_eq!(second?["created"], true);
    let data = a
        .call(
            "get_changelists",
            json!({"includeFiles":true}),
            Default::default(),
        )
        .await?;
    assert_eq!(data["changeLists"].as_array().unwrap().len(), 4);
    assert_eq!(data["changeLists"][0]["id"], "abc");
    assert_eq!(data["changeLists"][1]["isReadOnly"], true);
    assert!(
        b.call(
            "delete_changelist",
            json!({"name":"Managed"}),
            Default::default()
        )
        .await
        .is_err()
    );
    assert_eq!(fs::read_to_string(p.join(".idea/workspace.xml"))?, initial);
    Ok(())
}

#[tokio::test]
async fn invalid_status_limits_and_move_arguments_fail_before_changing_lists() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let engine = Engine::new(
        &[dir.path().into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    for limit in [-1, 0] {
        let error = engine
            .call("git_status", json!({"limit":limit}), Default::default())
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "limit must be > 0");
    }
    git(dir.path(), &["init", "-q"])?;
    let call = |name: &'static str, args| engine.call(name, args, Default::default());
    for (tool, args, expected) in [
        (
            "move_changes_to_changelist",
            json!({"changeListName":"New", "files":[]}),
            "`files` must not be empty",
        ),
        (
            "move_changes_to_changelist",
            json!({"changeListName":"New","files":["a.txt"],"createIfMissing":false}),
            "Changelist 'New' not found. Pass createIfMissing=true to create it",
        ),
        (
            "set_active_changelist",
            json!({"name":"New"}),
            "Changelist 'New' not found",
        ),
    ] {
        let error = call(tool, args).await.unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
    let page = call("get_changelists", json!({})).await?;
    assert_eq!(page["changeLists"].as_array().unwrap().len(), 1);
    assert_eq!(page["changeLists"][0]["name"], "Changes");
    Ok(())
}
