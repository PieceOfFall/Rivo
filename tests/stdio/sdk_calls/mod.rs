//! Simulate two SDK revisions with tiny local archives. Exercise persistence
//! across MCP processes without needing a particular JDK distribution.
mod conditional;
mod dispatch;
mod fixture;
mod initializers;
mod lookups;
mod parents;
use super::Client;
use anyhow::{Context, Result};
use serde_json::json;
use std::{fs, path::Path};

fn incoming(client: &mut Client, id: i32, target: &str, path: &[&str]) -> Result<String> {
    let result = client.call(
        id,
        "analyze_calls",
        json!({
            "symbolFqn": target, "analysisKind":"INCOMING_CALLS",
            "depth": 1, "treePath":path
        }),
    )?;
    assert_ne!(result["isError"], true, "{result}");
    Ok(result["content"][0]["text"].as_str().unwrap().to_string())
}

fn query(c: &mut Client, id: i32, symbol: &str) -> Result<String> {
    let result = c.call(
        id,
        "analyze_calls",
        json!({
            "symbolFqn":symbol, "analysisKind":"OUTGOING_CALLS","depth":1,
        }),
    )?;
    assert_ne!(result["isError"], true, "{result}");
    Ok(result["content"][0]["text"].as_str().unwrap().to_string())
}

#[test]
fn sdk_graph_is_lazy_and_recovers_across_processes_and_archive_replacement() -> Result<()> {
    let Ok(home) = std::env::var("JAVA_HOME") else {
        return Ok(());
    };
    let jdk = Path::new(&home);
    let dir = tempfile::tempdir()?;
    let app = dir.path().join("app");
    let sdk = fixture::Sdk::new(jdk, dir.path())?;
    let cache = dir.path().join("cache");
    let graphs = cache.join("sdk-calls-v1");
    fs::create_dir(&app)?;
    fs::write(
        app.join("Main.java"),
        "class Main { int local() { return 1; } }",
    )?;
    let start = || sdk.start(&app);
    sdk.install("First")?;
    let mut client = start()?;
    query(&mut client, 2, "Main.local")?;
    assert!(!graphs.exists());
    let expected = query(&mut client, 3, "sample.Api.run")?;
    assert!(expected.contains("sample.First.run(String)"), "{expected}");
    let inherited = query(&mut client, 4, "sample.Other.count")?;
    let result = client.call(
        5,
        "analyze_calls",
        json!({"symbolFqn":"sample.First.run","analysisKind":"INCOMING_CALLS","depth":1}),
    )?;
    let incoming = result["content"][0]["text"].as_str().unwrap();
    assert!(
        inherited.contains("sample.Parent.count()")
            && incoming.contains("sample.Calls.viaInterface(Api<String>)")
            && incoming.contains("sourceOnly(Api<String>) [2 usages")
            && incoming.contains("src.zip!/sample/Detached.java")
            && !incoming.contains("unrelated(")
            && incoming.contains("viaClass(First) [2 usages")
            && incoming.contains("sample.Calls.Inner(Api<String>)")
            && incoming.contains("sample.Calls.Inner(String, Api)")
            && incoming.contains("nested(Api<String>) [filePath=")
            && incoming.contains("repeated(Api<String>) [2 usages")
            && incoming.contains("src.zip!/sample/Examples.java")
            && incoming.contains("longList(int, int, int, int, int, int, int, ...)"),
        "{inherited}\n{incoming}"
    );
    let nested = client.call(
        6,
        "analyze_calls",
        json!({"symbolFqn":"sample.Api.run","analysisKind":"INCOMING_CALLS","depth":1,
            "treePath":["sample.Detached.sourceOnly(Api<String>)"]}),
    )?;
    assert!(
        nested["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("sample.Detached.branch(Api<String>)"),
        "{nested}"
    );
    assert!(
        !nested["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("cross("),
        "{nested}"
    );
    let standalone = client.call(
        7,
        "analyze_calls",
        json!({"symbolFqn":"sample.Detached.sourceOnly","analysisKind":"INCOMING_CALLS","depth":0}),
    )?;
    assert!(
        standalone["isError"] == true
            && standalone["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("No callable symbol"),
        "{standalone}"
    );
    let graph = fs::read_dir(&graphs)?
        .next()
        .context("no persisted SDK graph")??
        .path();
    let original = fs::metadata(&graph)?.modified()?;
    assert_eq!(query(&mut start()?, 2, "sample.Api.run")?, expected);
    sdk.attach("First", "updatedTool")?;
    let changed = client.call(
        8,
        "analyze_calls",
        json!({"symbolFqn":"sample.Api.run","analysisKind":"INCOMING_CALLS","depth":1}),
    )?;
    let text = changed["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("updatedTool(Api<String>) [2 usages")
            && text.contains("sample.Detached.throughField()")
            && !text.contains("toolsChain(")
            && text.contains("sample.Detached.throughSubtype(First)")
            && !text.contains("sourceOnly(")
            && !text.contains("unrelated("),
        "{text}"
    );
    assert_eq!(fs::metadata(&graph)?.modified()?, original);
    drop(client);
    fs::write(&graph, b"damaged")?;
    let mut client = start()?;
    assert_eq!(query(&mut client, 2, "sample.Api.run")?, expected);
    assert!(fs::metadata(&graph)?.len() > 7);
    sdk.install("Replacement")?;
    let current = query(&mut client, 3, "sample.Api.run")?;
    assert!(
        current.contains("sample.Replacement.run(String)") && !current.contains("First"),
        "{current}"
    );
    assert_eq!(fs::read_dir(&graphs)?.count(), 1);
    Ok(())
}
