use rivo_core::{Budget, Project, Search};
use serde_json::{Value, json};
use std::fs;
fn fixture() -> anyhow::Result<(tempfile::TempDir, Project)> {
    let dir = tempfile::tempdir()?;
    let p = dir.path();
    fs::create_dir_all(p.join("src/test"))?;
    fs::write(p.join("src/A.java"), "😀 f() {}\r\nx f()\r\n")?;
    fs::write(p.join("src/test/B.java"), "f()")?;
    fs::write(p.join("src/test/C.bin"), b"\0f()")?;
    fs::write(p.join("ignored.java"), "hidden")?;
    fs::write(p.join(".gitignore"), "/ignored.java\n")?;
    let project = Project::open(p)?;
    Ok((dir, project))
}
fn query(project: &Project, mode: &str, args: Value) -> anyhow::Result<Value> {
    let request: Search = serde_json::from_value(args)?;
    project.search(mode, &request, &Budget::seconds(2))
}
#[test]
fn filters_and_limits_have_stable_coordinates() -> anyhow::Result<()> {
    let (_dir, project) = fixture()?;
    let files = query(
        &project,
        "file",
        json!({"q":"*.java","paths":["src/","!**/test/**"]}),
    )?;
    assert_eq!(files, json!({"items":[{"filePath":"src/A.java"}]}));
    assert_eq!(
        query(&project, "file", json!({"q":"*.java"}))?["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        query(
            &project,
            "file",
            json!({"q":"*.java","includeExcluded":true})
        )?["items"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let literal = query(&project, "text", json!({"q":"f()","limit":1}))?;
    assert_eq!(
        literal,
        json!({"items":[{"filePath":"src/A.java","startLine":1,"startColumn":4,"endLine":1,"endColumn":7}],"more":true})
    );
    let regex = query(
        &project,
        "regex",
        json!({"q":"f\\(\\) \\{\\}\\nx","paths":["*.java"]}),
    )?;
    assert_eq!(regex["items"][0]["endLine"], 2);
    assert_eq!(regex["items"][0]["endColumn"], 2);
    assert!(query(&project, "regex", json!({"q":"["})).is_err());
    assert!(query(&project, "file", json!({"q":"*","limit":0})).is_err());
    assert_eq!(
        query(&project, "text", json!({"q":"f()"}))?["items"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    Ok(())
}
#[test]
fn tree_respects_depth_and_cancellation() -> anyhow::Result<()> {
    let (_dir, p) = fixture()?;
    fs::create_dir_all(p.root().join(".git"))?;
    let root_tree = p.tree(".", 2, &Budget::seconds(1))?;
    assert!(root_tree["tree"].as_str().unwrap().contains("├── .git/"));
    let result = p.tree("src", 2, &Budget::seconds(1))?;
    let tree = result["tree"].as_str().unwrap();
    assert!(tree.contains("├── A.java"));
    assert!(tree.contains("└── test/"));
    assert!(!tree.contains("B.java"));
    assert!(p.tree("src/../..", 2, &Budget::seconds(1)).is_err());
    let budget = Budget::seconds(1);
    budget.cancel.cancel();
    assert!(p.files(false, &budget).is_err());
    Ok(())
}

#[test]
fn search_subtasks_observe_parent_deadlines_and_cancellation() {
    use std::time::Duration;
    let expired = Budget::seconds(0);
    assert!(expired.capped(Duration::from_secs(10)).check().is_err());
    let parent = Budget::seconds(120);
    let query = parent.capped(Duration::from_secs(10));
    assert!(query.remaining() <= Duration::from_secs(10));
    assert!(parent.remaining() > Duration::from_secs(10));
    parent.cancel.cancel();
    assert!(query.check().is_err());
}
