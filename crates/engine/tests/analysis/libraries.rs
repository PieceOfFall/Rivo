mod navigation;
use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::json;
use std::{fs, process::Command};

#[tokio::test]
async fn source_archives_are_searchable_but_stay_in_bounds() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let project = tmp.path().join("app");
    fs::create_dir_all(project.join("lib"))?;
    fs::create_dir_all(tmp.path().join("org/demo"))?;
    let source = "package org.demo;\n/** A widget */\npublic class Widget { public int volume(int size){return size * 13;} }\n";
    fs::write(tmp.path().join("org/demo/Widget.java"), source)?;
    for dest in ["app/lib/widget-sources.jar", "outside.jar"] {
        assert!(
            Command::new(jdk.join("bin/jar"))
                .args(["cf", dest, "org/demo/Widget.java"])
                .current_dir(tmp.path())
                .status()?
                .success()
        );
    }
    fs::write(
        project.join("Use.java"),
        "import org.demo.Widget;\nclass Use { Widget w; int go(){return w.volume(3);} }\n",
    )?;
    let e = Engine::new(std::slice::from_ref(&project), Config::default())?;
    let graph = e
        .call(
            "analyze_calls",
            json!({"symbolFqn":"Use.go","analysisKind":"OUTGOING_CALLS"}),
            Default::default(),
        )
        .await?;
    assert!(
        graph
            .as_str()
            .unwrap()
            .contains("org.demo.Widget.volume(int)"),
        "{graph}"
    );
    let local = e
        .call(
            "search_symbol",
            json!({"q":"org.demo.Widget"}),
            Default::default(),
        )
        .await?;
    assert!(local["items"].as_array().unwrap().is_empty());
    let external = e
        .call(
            "search_symbol",
            json!({"q":"org.demo.Widget","include_external":true}),
            Default::default(),
        )
        .await?;
    let simple = e
        .call(
            "search_symbol",
            json!({"q":"volume","include_external":true,"paths":["**/Widget.java"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(simple, json!({"items":[]}));
    let enhanced = Engine::new(
        std::slice::from_ref(&project),
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let simple = enhanced
        .call(
            "search_symbol",
            json!({"q":"volume","include_external":true,"paths":["**/Widget.java"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(simple["items"][0]["startLine"], 3, "{simple}");
    let file = external["items"][0]["filePath"]
        .as_str()
        .expect("archive match");
    assert!(
        file.ends_with("lib/widget-sources.jar!/org/demo/Widget.java"),
        "{external}"
    );
    assert_eq!(external["items"][0]["startLine"], 2);
    let read = e
        .call("read_file", json!({"file_path":file}), Default::default())
        .await?;
    assert!(read.as_str().unwrap().contains("size * 13"));
    let docs = e
        .call(
            "get_symbol_info",
            json!({"filePath":"Use.java","line":2,"column":14}),
            Default::default(),
        )
        .await?;
    assert!(
        docs["documentation"].as_str().unwrap().contains("A widget"),
        "{docs}"
    );
    let method = e
        .call(
            "get_symbol_info",
            json!({"filePath":"Use.java","line":2,"column":41}),
            Default::default(),
        )
        .await?;
    assert_eq!(method["symbolInfo"]["name"], "volume");
    for path in [
        "../outside.jar!/org/demo/Widget.java",
        "lib/widget-sources.jar!/../Widget.java",
        "jrt://other!/java.base/../etc/passwd",
    ] {
        assert!(
            e.call("read_file", json!({"file_path":path}), Default::default())
                .await
                .is_err()
        );
    }
    Ok(())
}

#[tokio::test]
async fn sdk_symbol_paths_round_trip_and_support_java_documentation() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    if !jdk.join("lib/src.zip").is_file() && !jdk.join("src.zip").is_file() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    fs::write(
        tmp.path().join("Main.java"),
        "import java.util.ArrayList;\nclass Main { ArrayList<String> names; }\n",
    )?;
    let e = Engine::new(&[tmp.path().into()], Config::default())?;
    let hits = e
        .call(
            "search_symbol",
            json!({"q":"java.util.ArrayList","include_external":true,"limit":3}),
            Default::default(),
        )
        .await?;
    let file = hits["items"][0]["filePath"].as_str().expect("jdk match");
    if jdk.join("jre/lib/rt.jar").is_file() {
        assert!(
            file.ends_with("src.zip!/java/util/ArrayList.java"),
            "{file}"
        );
        let bytecode = format!(
            "jar:file:{}!/java/util/ArrayList.class",
            jdk.join("jre/lib/rt.jar").display()
        );
        let decompiled = e
            .call(
                "read_file",
                json!({"file_path":bytecode,"limit":60}),
                Default::default(),
            )
            .await?;
        assert!(
            decompiled.as_str().unwrap().contains("ArrayList")
                || decompiled.as_str().unwrap().contains("java.util"),
            "{decompiled}"
        );
        let modern = e
            .call(
                "search_symbol",
                json!({"q":"java.lang.Record","include_external":true}),
                Default::default(),
            )
            .await?;
        assert!(modern["items"].as_array().unwrap().is_empty(), "{modern}");
    }
    let text = e
        .call("read_file", json!({"file_path":file}), Default::default())
        .await?;
    assert!(text.as_str().unwrap().contains("public class ArrayList"));
    let location = format!("jrt://{}!/java.base/java/lang/String.class", jdk.display());
    let text = e
        .call(
            "read_file",
            json!({"file_path":location}),
            Default::default(),
        )
        .await?;
    assert!(text.as_str().unwrap().contains("class String"));
    let canonical_root = rivo_core::canonical_path(tmp.path())?;
    let relative = "../".repeat(canonical_root.ancestors().count() - 1);
    let from_idea = format!(
        "{}{}!/java.base/java/lang/String.class",
        relative,
        jdk.strip_prefix(std::path::MAIN_SEPARATOR_STR)
            .unwrap_or(&jdk)
            .display()
    );
    #[cfg(unix)]
    {
        let alias = e
            .call(
                "read_file",
                json!({"file_path":from_idea}),
                Default::default(),
            )
            .await?;
        assert_eq!(alias, text);
        assert!(
            e.call(
                "read_file",
                json!({"file_path":format!("{relative}etc!/java.base/java/lang/String.class")}),
                Default::default()
            )
            .await
            .is_err()
        );
    }
    let docs = e
        .call(
            "get_symbol_info",
            json!({"filePath":"Main.java","line":2,"column":16}),
            Default::default(),
        )
        .await?;
    assert_eq!(docs["symbolInfo"]["name"], "ArrayList");
    assert!(
        docs["documentation"]
            .as_str()
            .unwrap()
            .contains("Resizable-array"),
        "{docs}"
    );
    Ok(())
}

#[tokio::test]
async fn a_compiled_library_can_be_read_without_loading_its_code() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let stage = tempfile::tempdir()?;
    fs::create_dir(root.path().join("lib"))?;
    fs::write(
        stage.path().join("Badge.java"),
        "package sample; public class Badge { public static int times(int count){return count * 13;} }",
    )?;
    assert!(
        Command::new(jdk.join("bin/javac"))
            .args(["-parameters", "-d", ".", "Badge.java"])
            .current_dir(stage.path())
            .status()?
            .success()
    );
    let jar = root.path().join("lib/badge.jar");
    assert!(
        Command::new(jdk.join("bin/jar"))
            .arg("cf")
            .arg(&jar)
            .arg("sample/Badge.class")
            .current_dir(stage.path())
            .status()?
            .success()
    );
    let e = Engine::new(&[root.path().into()], Config::default())?;
    fs::write(
        root.path().join("Use.java"),
        "import sample.Badge; class Use { int go(){return Badge.times(8);} }",
    )?;
    let graph = e
        .call(
            "analyze_calls",
            json!({"symbolFqn":"Use.go","analysisKind":"OUTGOING_CALLS"}),
            Default::default(),
        )
        .await?;
    assert!(
        graph.as_str().unwrap().contains("sample.Badge.times(int)"),
        "{graph}"
    );
    assert!(
        graph
            .as_str()
            .unwrap()
            .contains("lib/badge.jar!/sample/Badge.class"),
        "{graph}"
    );
    let hits = e
        .call(
            "search_symbol",
            json!({"q":"sample.Badge.times","include_external":true}),
            Default::default(),
        )
        .await?;
    let simple = e
        .call(
            "search_symbol",
            json!({"q":"times","include_external":true,"paths":["**/Badge.class"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(simple, json!({"items":[]}));
    let enhanced = Engine::new(
        &[root.path().into()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let simple = enhanced
        .call(
            "search_symbol",
            json!({"q":"times","include_external":true,"paths":["**/Badge.class"]}),
            Default::default(),
        )
        .await?;
    let same = enhanced
        .call(
            "search_symbol",
            json!({"q":"sample.Badge.times","include_external":true}),
            Default::default(),
        )
        .await?;
    assert_eq!(simple["items"], same["items"], "{simple}");
    assert!(
        simple["items"][0]["filePath"]
            .as_str()
            .is_some_and(|p| p.ends_with("lib/badge.jar!/sample/Badge.class"))
    );
    let path = hits["items"][0]["filePath"].as_str().expect("bytecode hit");
    assert!(
        path.ends_with("lib/badge.jar!/sample/Badge.class"),
        "{hits}"
    );
    let text = e
        .call("read_file", json!({"file_path":path}), Default::default())
        .await?;
    let text = text.as_str().unwrap();
    assert!(
        text.contains("times(int") && (text.contains("* 13") || text.contains("imul")),
        "{text}"
    );
    Ok(())
}

#[tokio::test]
async fn generic_jar_type_variables_flow_into_java8_callbacks_and_chained_receivers() -> Result<()>
{
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let stage = tempfile::tempdir()?;
    fs::create_dir(root.path().join("lib"))?;
    fs::write(
        stage.path().join("Bucket.java"),
        r#"package sample;
public class Bucket<T> {
    public T read() { return null; }
    public static <V> V unwrap(V input) { return input; }
    public void each(java.util.function.Consumer<? super T> fn) {}
}"#,
    )?;
    assert!(
        std::process::Command::new(jdk.join("bin/javac"))
            .args(["-proc:none", "-d", ".", "Bucket.java"])
            .current_dir(stage.path())
            .status()?
            .success()
    );
    assert!(
        std::process::Command::new(jdk.join("bin/jar"))
            .arg("cf")
            .arg(root.path().join("lib/bucket.jar"))
            .arg("sample/Bucket.class")
            .current_dir(stage.path())
            .status()?
            .success()
    );
    fs::write(
        root.path().join("Use.java"),
        r#"import sample.Bucket;
class Payload { void ping(){} }
class Use {
    void go(Bucket<Payload> b, Payload p) {
        b.read().ping();
        Bucket.unwrap(p).ping();
        b.each(x -> x.ping());
    }
}"#,
    )?;
    let e = Engine::new(&[root.path().into()], Config::default())?;
    let graph = e
        .call(
            "analyze_calls",
            json!({"symbolFqn":"Use.go","analysisKind":"OUTGOING_CALLS","depth":1}),
            Default::default(),
        )
        .await?;
    let tree = graph.as_str().unwrap();
    assert!(tree.contains("ping() [3 usages"), "{tree}");
    assert!(
        tree.contains("lib/bucket.jar!/sample/Bucket.class"),
        "{tree}"
    );
    Ok(())
}
