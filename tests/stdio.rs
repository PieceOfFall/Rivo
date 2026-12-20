use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdout, Command, Stdio},
};
#[cfg(unix)]
#[path = "stdio/chrome.rs"]
mod chrome;
#[path = "stdio/maven_build.rs"]
mod maven_build;
#[path = "stdio/maven_cache.rs"]
mod maven_cache;
#[path = "stdio/output.rs"]
mod output;
#[path = "stdio/return_inference.rs"]
mod return_inference;
#[path = "stdio/sdk_calls/mod.rs"]
mod sdk_calls;
struct Client {
    child: Child,
    reader: BufReader<ChildStdout>,
}
impl Client {
    fn new(root: &std::path::Path, args: &[&str]) -> Result<Self> {
        Self::start(root, args, Command::new(env!("CARGO_BIN_EXE_rivo")))
    }
    fn start(root: &std::path::Path, args: &[&str], mut cmd: Command) -> Result<Self> {
        let mut child = cmd
            .arg("--root")
            .arg(root)
            .args(args)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let reader = BufReader::new(child.stdout.take().unwrap());
        let mut this = Self { child, reader };
        let reply=this.rpc(1,"initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"integration","version":"1"}}))?;
        assert_eq!(reply["serverInfo"]["name"], "rivo");
        assert!(reply["capabilities"]["tools"].is_object());
        this.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        Ok(this)
    }
    fn send(&mut self, msg: Value) -> Result<()> {
        let writer = self.child.stdin.as_mut().unwrap();
        writeln!(writer, "{msg}")?;
        writer.flush()?;
        Ok(())
    }
    fn rpc(&mut self, id: i32, method: &str, params: Value) -> Result<Value> {
        self.send(json!({"jsonrpc":"2.0","method":method,"params":params,"id":id}))?;
        loop {
            let mut line = String::new();
            anyhow::ensure!(self.reader.read_line(&mut line)? > 0, "Unexpected EOF");
            let reply: Value =
                serde_json::from_str(&line).context("Non-protocol output on stdout")?;
            if reply.get("id").is_none() {
                continue;
            }
            assert_eq!(reply["id"], id);
            assert!(reply.get("error").is_none(), "{reply}");
            return Ok(reply["result"].clone());
        }
    }
    fn call(&mut self, id: i32, name: &str, args: Value) -> Result<Value> {
        self.rpc(id, "tools/call", json!({"name":name,"arguments":args}))
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[test]
fn authentic_stdio_lifecycle_and_dynamic_route() -> Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("A.java"), "class A {}")?;
    let mut mcp = Client::new(dir.path(), &[])?;
    let list = mcp.rpc(2, "tools/list", json!({}))?;
    let tools = list["tools"].as_array().unwrap();
    let read = tools.iter().find(|t| t["name"] == "read_file").unwrap();
    assert_eq!(read["inputSchema"]["required"], json!(["file_path"]));
    assert!(tools.iter().all(|t| t["name"] != "open_file_in_editor"));
    let res = mcp.call(3, "read_file", json!({"file_path":"A.java"}))?;
    assert_eq!(res["content"][0]["text"], "L1: class A {}");
    let err = mcp.call(4, "read_file", json!({"file_path":"../README.md"}))?;
    assert_eq!(err["isError"], true);
    let err = mcp.call(
        5,
        "read_file",
        json!({"file_path":"A.java","start_line":false}),
    )?;
    assert_eq!(err["isError"], true);
    let q = mcp.call(6, "search_text", json!({"q":"class"}))?;
    let results: Value = serde_json::from_str(q["content"][0]["text"].as_str().unwrap())?;
    assert_eq!(results["items"][0]["filePath"], "A.java");
    assert_eq!(q["structuredContent"], results);
    assert_eq!(
        q["content"][0]["text"],
        r#"{"items":[{"filePath":"A.java","startLine":1,"startColumn":1,"endLine":1,"endColumn":6}]}"#
    );
    let via = mcp.call(
        7,
        "execute_tool",
        json!({"command":"search_text --q 'class' --paths '[\"*.java\"]'"}),
    )?;
    assert_eq!(q["content"], via["content"]);
    assert!(via.get("structuredContent").is_none(), "{via}");
    let mut enhanced = Client::new(dir.path(), &["--enhanced"])?;
    let extended = enhanced.call(
        2,
        "execute_tool",
        json!({"command":"search_text --q class"}),
    )?;
    assert_eq!(extended["structuredContent"], results);
    Ok(())
}
#[test]
fn router_only_honors_allowlist_and_project_boundary() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut mcp = Client::new(
        dir.path(),
        &["--router-only", "--allow-tools", "search_file"],
    )?;
    let list = mcp.rpc(2, "tools/list", json!({}))?;
    assert_eq!(list["tools"].as_array().unwrap().len(), 1);
    assert_eq!(list["tools"][0]["name"], "execute_tool");
    for (i, command) in [
        "read_file --file_path any",
        "execute_tool --command args",
        "search_file --q * --projectPath /",
    ]
    .into_iter()
    .enumerate()
    {
        let denied = mcp.call(i as i32 + 3, "execute_tool", json!({"command":command}))?;
        assert_eq!(denied["isError"], true);
    }
    let ok = mcp.call(6, "execute_tool", json!({"command":"search_file --q *"}))?;
    assert_eq!(ok["isError"], false);
    Ok(())
}

#[test]
fn development_profile_supports_checked_changes_and_guards_the_root() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut mcp = Client::new(dir.path(), &["--profile", "development"])?;
    let first = mcp.call(
        2,
        "create_new_file",
        json!({"pathInProject":"app/main.java","text":"class A {}\n"}),
    )?;
    assert_eq!(first["isError"], false);
    assert_eq!(first["content"][0]["text"], "[success]");
    let missing = mcp.call(
        12,
        "build_project",
        json!({"filesToRebuild":["app/missing.java"]}),
    )?;
    assert_eq!(missing["isError"], true);
    let canonical_root = rivo_core::canonical_path(dir.path())?;
    assert_eq!(
        missing["content"][0]["text"],
        format!(
            "File not found: {}",
            canonical_root.join("app/missing.java").display()
        )
    );
    let exists = mcp.call(
        3,
        "create_new_file",
        json!({"pathInProject":"app/main.java","text":"lost"}),
    )?;
    assert_eq!(exists["isError"], true);
    let patch=mcp.call(4,"apply_patch",json!({"patch":"*** Begin Patch\n*** Update File: app/main.java\n@@\n-class A {}\n+class B {}\n*** End Patch"}))?;
    assert_eq!(patch["isError"], false);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("app/main.java"))?,
        "class B {}\n"
    );
    let e = mcp.call(
        5,
        "create_new_file",
        json!({"pathInProject":"../escape","text":"bad"}),
    )?;
    assert_eq!(e["isError"], true);
    let mut readonly = Client::new(dir.path(), &[])?;
    let via = readonly.call(
        3,
        "execute_tool",
        json!({"command":"create_new_file --pathInProject unexpected"}),
    )?;
    assert_eq!(via["isError"], true);
    assert!(!dir.path().join("unexpected").exists());
    Ok(())
}

#[test]
fn index_changes_are_visible_within_one_stdio_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut mcp = Client::new(dir.path(), &["--enhanced", "--profile", "development"])?;
    let first = mcp.call(2, "index_project", json!({}))?;
    assert_eq!(first["structuredContent"]["files"], 0);
    mcp.call(
        3,
        "create_new_file",
        json!({"pathInProject":"src/X.java","text":"class X { void test(){} }"}),
    )?;
    let search = mcp.call(4, "search_symbol", json!({"q":"test"}))?;
    assert_eq!(
        search["structuredContent"]["items"][0]["filePath"],
        "src/X.java"
    );
    mcp.call(
        5,
        "create_new_file",
        json!({"pathInProject":"src/X.java","text":"class X { void read(){} }","overwrite":true}),
    )?;
    let second = mcp.call(6, "skill_search", json!({"mode":"symbol","q":"test"}))?;
    assert_eq!(second["structuredContent"]["items"], json!([]));
    Ok(())
}
