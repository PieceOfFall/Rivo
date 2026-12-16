use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::json;
use std::fs;

#[tokio::test]
async fn navigation_returns_declarations_and_pageable_hierarchies() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Widget.java"),
        r#"package app;
public class Widget {
 /** Write two messages. */
 static void write() { log(); log(); save(); }
 static void log() { }
 static void save() { write(); }
}
"#,
    )?;
    fs::write(
        dir.path().join("Caller.java"),
        r#"package app;
class Caller { void call() { Widget.write(); } }
"#,
    )?;
    let engine = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let info = engine
        .call(
            "get_symbol_info",
            json!({"filePath":"Caller.java","line":2,"column":38}),
            Default::default(),
        )
        .await?;
    let s = &info["symbolInfo"];
    assert_eq!(s["declarationLine"], 4);
    assert_eq!(s["language"], "Java");
    assert_eq!(s["declarationFile"], "Widget.java");
    assert!(
        s["declarationText"]
            .as_str()
            .unwrap()
            .contains("Write two messages.")
    );
    assert!(
        info["documentation"]
            .as_str()
            .unwrap()
            .contains("Write two messages.")
    );
    let mut req =
        json!({"symbolFqn":"app.Widget.write","analysisKind":"OUTGOING_CALLS","maxChildren":1});
    let tree = engine
        .call("analyze_calls", req.clone(), Default::default())
        .await?;
    let first = tree.as_str().unwrap();
    assert!(first.contains("2 usages"));
    assert!(first.contains("treePath=[\"app.Widget.log()\"]"));
    assert!(first.contains("… and 1 more") && first.contains("childOffset=1"));
    req["childOffset"] = json!(1);
    let tree = engine
        .call("analyze_calls", req.clone(), Default::default())
        .await?;
    assert!(tree.as_str().unwrap().contains("app.Widget.save()"));
    req["treePath"] = json!(["app.Widget.save()"]);
    req["childOffset"] = json!(0);
    req["depth"] = json!(0);
    let tree = engine
        .call("analyze_calls", req.clone(), Default::default())
        .await?;
    assert_eq!(tree.as_str().unwrap().lines().count(), 1);
    req["treePath"] = json!(["app.Caller.call()"]);
    assert!(
        engine
            .call("analyze_calls", req, Default::default())
            .await
            .is_err()
    );
    let usages = engine
        .call(
            "find_usages",
            json!({"symbolFqn":"app.Widget.write()"}),
            Default::default(),
        )
        .await?;
    assert_eq!(usages["total"], 2);
    Ok(())
}
