//! Read-only Java 8 checks on binary-only dependencies. Compile each JAR in
//! a separate directory and never add its sources to the indexed project.
use anyhow::{Context, Result, ensure};
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command, sync::Arc};

fn library(jdk: &Path, archive: &Path, failure: &str) -> Result<()> {
    let build = tempfile::tempdir()?;
    let root = build.path();
    fs::write(
        root.join("Failure.java"),
        format!(
            r#"package ext;
public class Failure extends {failure} {{}}"#
        ),
    )?;
    fs::write(
        root.join("Storage.java"),
        r#"package ext;
public class Storage implements AutoCloseable {
    public Storage() {}
    public Storage(String path) throws Failure {}
    public String fetch(int n) throws Failure { return ""; }
    public String fetch(String id) { return ""; }
    public static void collect(String path, int... indexes) throws Failure {}
    public void release() throws java.io.IOException {}
    public static <E extends Exception> void fail(E value) throws E { throw value; }
    public static class Action<E extends Exception> { public void run() throws E {} }
    public static class Sender { public void send() throws Failure {} }
    public static class Channel extends Sender {}
    public static class Bound extends Storage {
        public Bound() throws Failure { this("fromBound"); }
        public Bound(String path) throws Failure { super(path); }
        public Bound(int n) throws Failure {
            super(new Storage().fetch(n));
            try { release(); } catch(java.io.IOException ignored) {}
        }
    }
    public static Channel connect(){return new Channel();}
    public int count(){return 3;}
    protected void configure(String name) {}
    public interface Reader {String get(String key);}
    public static void consume(Reader reader) {}
    public interface Decoder {String decode(int n);}
    public static String decode(int n){return "";}
    public static String decode(String s){return s;}
    public static void collect(int size) {}
    public void close() throws java.io.IOException {}
}
"#,
    )?;
    let classes = root.join("classes");
    fs::create_dir_all(&classes)?;
    let javac = Command::new(jdk.join("bin/javac"))
        .current_dir(root)
        .args([
            "-proc:none",
            "-source",
            "8",
            "-target",
            "8",
            "-d",
            "classes",
            "Storage.java",
            "Failure.java",
        ])
        .output()?;
    ensure!(
        javac.status.success(),
        "{}",
        String::from_utf8_lossy(&javac.stderr)
    );
    let dest = archive.parent().context("Missing JAR directory")?;
    fs::create_dir_all(dest)?;
    let tmp = dest.join("storage.jar.next");
    let jar = Command::new(jdk.join("bin/jar"))
        .current_dir(classes)
        .arg("cf")
        .arg(&tmp)
        .arg(".")
        .output()?;
    ensure!(
        jar.status.success(),
        "{}",
        String::from_utf8_lossy(&jar.stderr)
    );
    fs::rename(&tmp, archive)?;
    Ok(())
}

fn open(path: &Path) -> Result<Arc<Engine>> {
    Engine::new(&[path.to_owned()], Config::default())
}

const USER: &str = r#"package demo;
import ext.Storage;
import static ext.Storage.collect;
class Example {
    Storage create(){return new Storage("x");}
    String read(Storage s){return s.fetch(1);}
    String safe(Storage s){return s.fetch("id");}
    void grouped(){collect("data",1,2,3);}
    void done(Storage s){s.release();}
    void recovered(Storage s) throws java.io.IOException {s.release();}
    void handled(Storage s){try{s.fetch(1);} catch(ext.Failure f){}}
    Storage.Reader via(Storage s){return s::fetch;}
    void closeAll(Storage s) throws Exception {s.close();}
}
"#;

async fn errors(engine: &Arc<Engine>, path: &str) -> Result<Vec<(u64, String)>> {
    let out = engine
        .call(
            "get_file_problems",
            json!({"filePath":path,"errorsOnly":true}),
            Default::default(),
        )
        .await?;
    let findings = out["errors"].as_array().context("File diagnostics")?;
    messages(findings)
}

fn messages(findings: &[Value]) -> Result<Vec<(u64, String)>> {
    findings
        .iter()
        .map(|e| {
            Ok((
                e["line"].as_u64().context("source line")?,
                e["description"].as_str().context("diagnostic")?.to_owned(),
            ))
        })
        .collect()
}

fn expected(checked: bool) -> Vec<(u64, String)> {
    let diagnostic = "Unhandled exception: ext.Failure";
    let mut messages = Vec::new();
    if checked {
        for at in [5, 6, 8] {
            messages.push((at, diagnostic.to_owned()));
        }
    }
    messages.push((9, "Unhandled exception: java.io.IOException".into()));
    messages
}

mod annotations;
mod assertions;
mod binary_docs;
mod calls;
mod doc_access;
mod documentation;
mod hierarchy;
mod idea;
mod runtime;
