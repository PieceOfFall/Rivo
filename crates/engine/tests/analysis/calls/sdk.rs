//! SDK internals are read-only callers and implementations in strict call
//! trees. Their references must never become editable project usages.
mod reflection;
use super::{Config, Engine, IN, OUT, Result, calls, fs, json};

fn sdk() -> bool {
    rivo_toolchain::jdk::java_home().is_some_and(|home| {
        home.join("jre/lib/rt.jar").is_file()
            || home.join("jmods/java.base.jmod").is_file()
            || home.join("lib/modules").is_file()
    })
}

const SOURCE: &str = r#"package client;
import java.util.Optional;
import java.util.List;
class Demo {
    String fallback(Optional<String> value) { return value.orElse("other"); }
    long length(List<String> words) { return words.stream().map(String::trim).count(); }
}
"#;

#[tokio::test]
async fn strict_sdk_incoming_calls_are_separate_from_the_project_hierarchy() -> Result<()> {
    if !sdk() {
        return Ok(());
    }
    let t = tempfile::tempdir()?;
    fs::write(t.path().join("Demo.java"), SOURCE)?;
    let engine = Engine::new(&[t.path().to_owned()], Config::default())?;
    let result = calls(
        &engine,
        "java.util.Optional.orElse",
        IN,
        json!({"depth":1,"maxChildren":500,"timeout":60000}),
    )
    .await?;
    assert!(
        result.contains("client.Demo.fallback(Optional<String>)"),
        "{result}"
    );
    assert!(
        result
            .lines()
            .skip(1)
            .any(|line| line.contains("!/") && line.contains("treePath=[\"")),
        "{result}"
    );
    let simple = Engine::new(
        &[t.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let project=simple.call("get_call_hierarchy",json!({"symbolFqn":"java.util.Optional.orElse","analysisKind":"INCOMING_CALLS","depth":1}), Default::default()).await?;
    let children = project["children"].as_array().unwrap();
    assert_eq!(children.len(), 1, "{project}");
    assert_eq!(
        children[0]["symbol"],
        "client.Demo.fallback(Optional<String>)"
    );
    Ok(())
}

#[tokio::test]
async fn sdk_implementations_can_be_paged_and_followed_by_tree_path() -> Result<()> {
    if !sdk() {
        return Ok(());
    }
    let t = tempfile::tempdir()?;
    fs::write(t.path().join("Demo.java"), SOURCE)?;
    let engine = Engine::new(&[t.path().to_owned()], Config::default())?;
    let result = calls(
        &engine,
        "client.Demo.length",
        OUT,
        json!({"depth":2,"timeout":60000}),
    )
    .await?;
    let api = "java.util.stream.Stream.map(Function<? super T, ? extends R>)";
    let implementation =
        "java.util.stream.ReferencePipeline.map(Function<? super P_OUT, ? extends R>)";
    assert!(
        result.contains(&format!(r#"["{api}","{implementation}"]"#)),
        "{result}"
    );
    let branch = calls(
        &engine,
        "client.Demo.length",
        OUT,
        json!({"depth":0,"treePath":[api,implementation]}),
    )
    .await?;
    assert!(
        branch.contains("ReferencePipeline") && branch.lines().count() == 1,
        "{branch}"
    );
    let incoming = calls(
        &engine,
        "java.util.Collection.stream",
        IN,
        json!({"depth":1,"maxChildren":1000}),
    )
    .await?;
    assert!(
        incoming.contains("client.Demo.length(List<String>)"),
        "{incoming}"
    );
    let page = calls(
        &engine,
        "java.util.Collection.stream",
        OUT,
        json!({"depth":1,"maxChildren":1}),
    )
    .await?;
    assert!(page.contains("childOffset=1"), "{page}");
    let next = calls(
        &engine,
        "java.util.Collection.stream",
        OUT,
        json!({"depth":1,"maxChildren":1,"childOffset":1}),
    )
    .await?;
    assert_ne!(page.lines().nth(1), next.lines().nth(1), "{page}");
    Ok(())
}

#[tokio::test]
async fn array_factory_calls_agree_with_sdk_documentation_and_hierarchy() -> Result<()> {
    if !sdk() {
        return Ok(());
    }
    let t = tempfile::tempdir()?;
    fs::write(
        t.path().join("pom.xml"),
        "<project><artifactId>calls</artifactId><properties><java.version>8</java.version></properties></project>",
    )?;
    let source = r#"package client;
class Scan {
    long count(String[] args,int[] codes){
        long first=java.util.Arrays.stream(args).count();
        long second=java.util.Arrays.stream(codes).count();
        int n=Math.min(args.length,2);
        String s=new StringBuilder("xyz").substring(1);
        return first+second+n+s.length();
    }
}
"#;
    fs::write(t.path().join("Scan.java"), source)?;
    let engine = Engine::new(&[t.path().to_owned()], Config::default())?;
    let result = calls(
        &engine,
        "client.Scan.count",
        OUT,
        json!({"depth":1,"timeout":60000}),
    )
    .await?;
    for signature in [
        "java.util.stream.Stream.count()",
        "java.util.stream.IntStream.count()",
        "java.lang.Math.min(int, int)",
    ] {
        assert!(result.contains(signature), "{signature}: {result}");
    }
    let home = rivo_toolchain::jdk::java_home().unwrap();
    if home.join("src.zip").is_file() || home.join("lib/src.zip").is_file() {
        for (line, method, path) in [
            (4, "count", "util/stream/Stream"),
            (5, "count", "util/stream/IntStream"),
            (6, "min", "lang/Math"),
            (7, "substring", "lang/AbstractStringBuilder"),
        ] {
            let column = source.lines().nth(line - 1).unwrap().rfind(method).unwrap() + 1;
            let info = engine
                .call(
                    "get_symbol_info",
                    json!({"filePath":"Scan.java","line":line,"column":column}),
                    Default::default(),
                )
                .await?;
            let sym = &info["symbolInfo"];
            assert_eq!(sym["name"], method, "{sym}");
            assert!(
                sym["declarationFile"]
                    .as_str()
                    .is_some_and(|s| s.ends_with(&format!("java/{path}.java"))),
                "{sym}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn platform_callers_resolve_static_fields_and_preserve_overloads() -> Result<()> {
    if !sdk() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Output.java"),
        r#"package client;
import static java.lang.System.out;
class Output {
    String text(int n) { return "" + n; }
    String text(String s) { return s; }
    void write() {
        System.out.println(text("a"));
        System.err.println(text(2));
        System.out.println(7);
        out.println("b");
    }
}
class Local {
    static final Local out = new Local();
    void println(String s) {}
    void write() { Local.out.println("local"); }
}"#,
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    for (ty, expected) in [("java.lang.String", 3), ("int", 1)] {
        let result = calls(
            &e,
            &format!("java.io.PrintStream.println({ty})"),
            IN,
            json!({"depth":0, "treePath":["client.Output.write()"], "timeout":60000}),
        )
        .await?;
        assert_eq!(result.contains("3 usages,"), expected == 3, "{result}");
        if expected == 1 {
            assert!(!result.contains("usages,"), "{result}");
        }
    }
    let local = calls(
        &e,
        "java.io.PrintStream.println(java.lang.String)",
        IN,
        json!({"depth":0, "treePath":["client.Local.write()"], "timeout":60000}),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(local.contains("treePath component not found"), "{local}");
    Ok(())
}

#[tokio::test]
async fn a_nested_sdk_ancestor_is_resolved_in_its_owning_file_for_explicit_and_implicit_receivers()
-> Result<()> {
    if !sdk() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/navigation/call-receivers/Store.java");
    fs::copy(sample, root.path().join("Store.java"))?;
    let engine = Engine::new(&[root.path().to_owned()], Config::default())?;
    for (caller, declaration) in [
        ("Store.remove", "AbstractMap.SimpleImmutableEntry"),
        ("Store.read", "AbstractMap.SimpleImmutableEntry"),
        ("Store.readNode", "AbstractMap.SimpleEntry"),
        ("Store.fromMap", "Map.Entry"),
        ("Store.direct", "AbstractMap.SimpleImmutableEntry"),
        ("Store.fromCall", "AbstractMap.SimpleImmutableEntry"),
        ("Store.fromLocal", "AbstractMap.SimpleImmutableEntry"),
        ("Store.inline", "AbstractMap.SimpleImmutableEntry"),
        ("Item.base", "AbstractMap.SimpleImmutableEntry"),
        ("Item.local", "AbstractMap.SimpleImmutableEntry"),
        ("Client.typed", "AbstractMap.SimpleImmutableEntry"),
        ("Client.qualified", "AbstractMap.SimpleImmutableEntry"),
        ("Client.nested", "AbstractMap.SimpleImmutableEntry"),
        ("Client.simple", "AbstractMap.SimpleImmutableEntry"),
        ("Client.entry", "Map.Entry"),
    ] {
        let output = calls(&engine, &format!("check.{caller}"), OUT, json!({"depth":1})).await?;
        assert!(
            output.contains(&format!("java.util.{declaration}.getValue()")),
            "{output}"
        );
        assert_eq!(output.matches(".getValue()").count(), 1, "{output}");
    }
    let hash = calls(&engine, "check.Store.asHash", OUT, json!({"depth":1})).await?;
    assert!(
        hash.contains("java.util.AbstractMap.SimpleImmutableEntry.hashCode()"),
        "{hash}"
    );
    assert!(!hash.contains("java.lang.Object.hashCode"), "{hash}");
    Ok(())
}
