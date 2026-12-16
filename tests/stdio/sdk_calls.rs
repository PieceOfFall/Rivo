//! Simulate two SDK revisions with tiny local archives. Exercise persistence
//! across MCP processes without needing a particular JDK distribution.
use super::Client;
use anyhow::{Context, Result};
use serde_json::json;
use std::{fs, path::Path, process::Command};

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
    let sdk = dir.path().join("sdk");
    let cache = dir.path().join("cache");
    let graphs = cache.join("sdk-calls-v1");
    fs::create_dir(&app)?;
    fs::create_dir_all(sdk.join("bin"))?;
    fs::create_dir_all(sdk.join("jre/lib"))?;
    for tool in ["javac", "java"] {
        fs::write(
            sdk.join(format!("bin/{tool}{}", std::env::consts::EXE_SUFFIX)),
            "",
        )?;
    }
    fs::write(
        app.join("Main.java"),
        "class Main { int local() { return 1; } }",
    )?;
    let install = |name: &str| -> Result<()> {
        let out = dir.path().join(name);
        fs::create_dir(&out)?;
        let text = format!(
            "package sample; public interface Api<T> {{ T run(T x); }}
final class {name} implements Api<String> {{ public String run(String x) {{ return x; }} }}
interface Other {{ int count(); }}
class Parent {{ public int count() {{ return 0; }} }}
class Child extends Parent implements Other {{}}"
        );
        fs::write(out.join("Api.java"), text)?;
        fs::create_dir_all(out.join("source/sample"))?;
        fs::write(out.join("source/sample/Examples.java"),format!("package sample; class Calls {{
           String viaInterface(Api<String> api) {{ return api.run(null); }}
           class Inner {{
              Inner(Api<String> api) {{ api.run(null); }}
              Inner(String s, Api raw) {{ raw.run(s); }}
           }}
           void nested(Api<String> api) {{
              try {{
                 try {{ System.gc(); }} finally {{ System.gc(); }}
              }} finally {{
                 api.run(null);
              }}
           }}
           void repeated(Api<String> api) {{
              try {{
                 System.gc();
              }} finally {{
                 api.run(null); api.run(null);
              }}
           }}
           String viaClass({name} impl) {{ return impl.run(null); }}
           int longList(int a,int b,int c,int d,int e,int f,int g,int h,{name} impl) {{ impl.run(null); return 0; }}
        }}"))?;
        assert!(
            Command::new(jdk.join("bin/javac"))
                .current_dir(&out)
                .args(["-d", ".", "Api.java", "source/sample/Examples.java"])
                .status()?
                .success()
        );
        assert!(
            Command::new(jdk.join("bin/jar"))
                .current_dir(&out)
                .arg("cf")
                .arg(out.join("rt.jar"))
                .arg("sample")
                .status()?
                .success()
        );
        assert!(
            Command::new(jdk.join("bin/jar"))
                .current_dir(out.join("source"))
                .arg("cf")
                .arg(out.join("src.zip"))
                .arg("sample")
                .status()?
                .success()
        );
        fs::rename(out.join("src.zip"), sdk.join("src.zip"))?;
        fs::rename(out.join("rt.jar"), sdk.join("jre/lib/rt.jar"))?;
        Ok(())
    };
    let start = || -> Result<Client> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rivo"));
        cmd.env("RIVO_JAVA_HOME", &sdk)
            .env("RIVO_CACHE_DIR", &cache);
        Client::start(&app, &[], cmd)
    };
    install("First")?;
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
            && incoming.contains("viaClass(First) [2 usages")
            && incoming.contains("sample.Calls.Inner(Api<String>)")
            && incoming.contains("sample.Calls.Inner(String, Api)")
            && incoming.contains("nested(Api<String>) [filePath=")
            && incoming.contains("repeated(Api<String>) [2 usages")
            && incoming.contains("src.zip!/sample/Examples.java")
            && incoming.contains("longList(int, int, int, int, int, int, int, ...)"),
        "{inherited}\n{incoming}"
    );
    drop(client);
    let graph = fs::read_dir(&graphs)?
        .next()
        .context("no persisted SDK graph")??
        .path();
    let original = fs::metadata(&graph)?.modified()?;
    assert_eq!(query(&mut start()?, 2, "sample.Api.run")?, expected);
    assert_eq!(fs::metadata(&graph)?.modified()?, original);
    fs::write(&graph, b"damaged")?;
    let mut client = start()?;
    assert_eq!(query(&mut client, 2, "sample.Api.run")?, expected);
    assert!(fs::metadata(&graph)?.len() > 7);
    install("Replacement")?;
    let current = query(&mut client, 3, "sample.Api.run")?;
    assert!(
        current.contains("sample.Replacement.run(String)") && !current.contains("First"),
        "{current}"
    );
    assert_eq!(fs::read_dir(&graphs)?.count(), 1);
    Ok(())
}
