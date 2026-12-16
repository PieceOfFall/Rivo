//! A shallow request must not resolve bodies outside its requested depth.
use super::{Config, Engine, IN, OUT, Result, calls, fs, json};
use std::process::Command;

#[tokio::test]
async fn a_broken_class_beyond_the_requested_depth_cannot_hide_a_source_edge() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("lib"))?;
    let staging = tempfile::tempdir()?;
    fs::create_dir(staging.path().join("ext"))?;
    fs::write(staging.path().join("ext/Damaged.class"), b"truncated")?;
    let archive = Command::new(home.join("bin/jar"))
        .current_dir(staging.path())
        .arg("cf")
        .arg(root.join("lib/client.jar"))
        .arg("ext/Damaged.class")
        .output()?;
    assert!(
        archive.status.success(),
        "{}",
        String::from_utf8_lossy(&archive.stderr)
    );
    fs::write(
        root.join("App.java"),
        r#"package shallow;
import ext.Damaged;
class App {
    void caller() { target(); }
    void target() { Damaged.unreadable(); }
}"#,
    )?;
    for enhanced in [false, true] {
        let e = Engine::new(
            &[root.to_owned()],
            Config {
                enhanced,
                ..Default::default()
            },
        )?;
        let root_only = calls(&e, "shallow.App.target", OUT, json!({"depth":0})).await?;
        assert_eq!(root_only.lines().count(), 1, "{root_only}");
        let out = calls(&e, "shallow.App.caller", OUT, json!({"depth":1})).await?;
        assert!(out.contains("shallow.App.target()"), "{out}");
        let inc = calls(&e, "shallow.App.target", IN, json!({"depth":1})).await?;
        assert!(inc.contains("shallow.App.caller()"), "{inc}");
        let path = calls(
            &e,
            "shallow.App.caller",
            OUT,
            json!({"treePath":["shallow.App.target()"], "depth":0}),
        )
        .await?;
        assert!(path.starts_with("└─ + target()"), "{path}");
        // The exact same archive entry really is requested at depth 2.
        let result = calls(&e, "shallow.App.caller", OUT, json!({"depth":2})).await;
        assert!(result.unwrap_err().to_string().contains("classfile"));
    }
    Ok(())
}

#[tokio::test]
async fn child_pages_preserve_the_tree_paths_of_a_single_unbounded_walk() -> Result<()> {
    let project = tempfile::tempdir()?;
    let mut source = String::from("package pages; class Calls {\n    void all() {");
    for i in 0..17 {
        source.push_str(&format!("visit({i}); h{i}(); "));
    }
    source.push_str("}\n    void visit(int id) {}\n");
    for i in 0..17 {
        source.push_str(&format!("    void h{i}() {{ visit({i}); }}\n"));
    }
    source.push_str("}\n");
    fs::write(project.path().join("Calls.java"), source)?;
    let engine = Engine::new(&[project.path().into()], Default::default())?;
    for (query, kind) in [("pages.Calls.all()", OUT), ("pages.Calls.visit(int)", IN)] {
        let paths = |tree: String| -> Vec<String> {
            tree.lines()
                .filter_map(|line| {
                    let (_, rest) = line.split_once("treePath=[\"")?;
                    let (path, _) = rest.split_once("\"]")?;
                    Some(path.to_owned())
                })
                .collect()
        };
        let all = paths(calls(&engine, query, kind, json!({"depth":1,"maxChildren":100})).await?);
        assert_eq!(all.len(), 18, "{query} {all:?}");
        assert_eq!(
            all.iter().collect::<std::collections::HashSet<_>>().len(),
            all.len()
        );
        for width in [1, 4, 7, 18] {
            let mut pages = Vec::new();
            for start in (0..all.len()).step_by(width) {
                let page = calls(
                    &engine,
                    query,
                    kind,
                    json!({"depth":1,"maxChildren":width,"childOffset":start}),
                )
                .await?;
                let part = paths(page);
                assert_eq!(
                    part.len(),
                    width.min(all.len() - start),
                    "{query} offset={start}"
                );
                pages.extend(part);
            }
            assert_eq!(pages, all, "{query} page size {width}");
        }
    }
    Ok(())
}
