use super::{Arc, Engine, Result, fs, json, library, open};

const CLIENT: &str = r#"package client;
import ext.Storage;
import ext.Storage.Channel;
import static ext.Storage.decode;
class Client {
    void use() throws Exception {
        Channel channel=new Channel();
        channel.send();
        Storage.connect().send();
    }
    void route(int count) {}
    void route(String value) {}
    void viaCount(Storage storage) { route(storage.count()); }
    void viaId(Storage storage) { route(storage.fetch("key")); }
    void capture(Storage storage) {
        Storage.Reader reader = storage::fetch;
        Storage.Decoder decoder = Storage::decode;
        Storage.decode(1);
        decode("s");
        ext.Storage.decode(2);
        new Object();
    }
    Storage.Reader result(Storage a) { return a::fetch; }
    void arg(Storage a) { Storage.consume(a::fetch); }
    void assignment(Storage a) { Storage.Reader fn; fn = a::fetch; }
    void cast(Storage a) { Object fn = (Storage.Reader) a::fetch; }
    void nested(Storage a) { java.util.function.Supplier<Storage.Reader> fn = () -> a::fetch; }
    void stat() { Storage.Decoder fn = Storage::decode; }
    void unrelated(Storage a) { Object fn = a::fetch; }
}
"#;

async fn project() -> Result<Option<(tempfile::TempDir, Arc<Engine>)>> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(None);
    };
    let temp = tempfile::tempdir()?;
    library(&home, &temp.path().join("lib/storage.jar"), "Exception")?;
    fs::write(temp.path().join("Client.java"), CLIENT)?;
    let engine = open(temp.path())?;
    Ok(Some((temp, engine)))
}

#[tokio::test]
async fn incoming_and_outgoing_include_inherited_members_of_a_nested_library_class() -> Result<()> {
    let Some((_dir, e)) = project().await? else {
        return Ok(());
    };
    for (name, kind, wanted) in [
        (
            "client.Client.use",
            "OUTGOING_CALLS",
            "ext.Storage.Sender.send()",
        ),
        (
            "ext.Storage.Sender.send",
            "INCOMING_CALLS",
            "client.Client.use()",
        ),
    ] {
        let report = e
            .call(
                "analyze_calls",
                json!({"symbolFqn":name,"analysisKind":kind,"depth":1}),
                Default::default(),
            )
            .await?;
        let tree = report.as_str().unwrap();
        assert!(tree.contains(wanted) && tree.contains("2 usages"), "{tree}");
        assert!(
            tree.contains("lib/storage.jar!/ext/Storage.class") && !tree.contains("Storage$"),
            "{tree}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn binary_overload_choices_display_parameter_names_and_signatures() -> Result<()> {
    let Some((_dir, e)) = project().await? else {
        return Ok(());
    };
    let error = e
        .call(
            "analyze_calls",
            json!({"symbolFqn":"ext.Storage.fetch","analysisKind":"INCOMING_CALLS","depth":1}),
            Default::default(),
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("fetch(int i)")
            && error.contains("fetch(String s)")
            && error.contains("symbolFqn: ext.Storage.fetch(int)"),
        "{error}"
    );
    Ok(())
}

#[tokio::test]
async fn target_typing_follows_the_context_of_a_compiled_method_reference() -> Result<()> {
    let Some((_dir, e)) = project().await? else {
        return Ok(());
    };
    for name in [
        "result",
        "arg",
        "assignment",
        "cast",
        "nested",
        "stat",
        "unrelated",
    ] {
        let result = e
            .call(
                "analyze_calls",
                json!({
                    "symbolFqn": format!("client.Client.{name}"),
                    "analysisKind": "OUTGOING_CALLS", "depth": 1
                }),
                Default::default(),
            )
            .await?;
        let tree = result.as_str().unwrap();
        let targets: Vec<_> = tree
            .lines()
            .skip(1)
            .filter_map(|line| {
                line.split_once("treePath=[\"")?
                    .1
                    .split_once("\"]")
                    .map(|(t, _)| t)
            })
            .collect();
        let expected: &[&str] = match name {
            "arg" => &["ext.Storage.consume(Reader)", "ext.Storage.fetch(String)"],
            "stat" => &["ext.Storage.decode(int)"],
            "unrelated" => &[],
            _ => &["ext.Storage.fetch(String)"],
        };
        assert_eq!(targets, expected, "{tree}");
    }
    Ok(())
}

#[tokio::test]
async fn method_references_load_the_nested_target_interface_even_without_an_invocation()
-> Result<()> {
    let Some((_dir, e)) = project().await? else {
        return Ok(());
    };
    let tree = e
        .call(
            "analyze_calls",
            json!({"symbolFqn":"client.Client.capture","analysisKind":"OUTGOING_CALLS","depth":1}),
            Default::default(),
        )
        .await?;
    let tree = tree.as_str().unwrap();
    assert!(
        tree.contains("ext.Storage.fetch(String)") && !tree.contains("fetch(int)"),
        "{tree}"
    );
    assert!(
        tree.lines()
            .any(|line| line.contains("ext.Storage.decode(int)") && line.contains("3 usages")),
        "{tree}"
    );
    assert!(tree.contains("ext.Storage.decode(String)"), "{tree}");
    Ok(())
}

#[tokio::test]
async fn binary_constructor_edges_follow_the_invoked_descriptor() -> Result<()> {
    let Some((_dir, e)) = project().await? else {
        return Ok(());
    };
    let tree = e.call("analyze_calls",
        json!({"symbolFqn":"ext.Storage.Bound.Bound()","analysisKind":"OUTGOING_CALLS","depth":3}),
        Default::default()).await?;
    let tree = tree.as_str().unwrap();
    assert!(
        tree.contains(r#"["ext.Storage.Bound(String)","ext.Storage(String)"]"#),
        "{tree}"
    );
    assert!(!tree.contains("ext.Storage()"), "{tree}");
    if rivo_toolchain::jdk::java_home().is_some_and(|jdk| jdk.join("jre/lib/rt.jar").exists()) {
        assert!(tree.contains("java.lang.Object()"), "{tree}");
    }
    let with_handler = e.call("analyze_calls",
        json!({"symbolFqn":"ext.Storage.Bound.Bound(int)","analysisKind":"OUTGOING_CALLS","depth":1}),
        Default::default()).await?;
    let tree = with_handler.as_str().unwrap();
    assert!(
        tree.contains(r#"["ext.Storage(String)"]"#) && !tree.contains("ext.Storage()"),
        "{tree}"
    );
    Ok(())
}

#[tokio::test]
async fn incoming_queries_still_resolve_arguments_supplied_by_a_binary_dependency() -> Result<()> {
    let Some((_dir, e)) = project().await? else {
        return Ok(());
    };
    for (arg, selected, rejected) in [
        ("int", "viaCount", "viaId"),
        ("String", "viaId", "viaCount"),
    ] {
        let symbol = format!("client.Client.route({arg})");
        let report = e
            .call(
                "analyze_calls",
                json!({"symbolFqn":symbol,"analysisKind":"INCOMING_CALLS","depth":1}),
                Default::default(),
            )
            .await?;
        let tree = report.as_str().unwrap();
        assert!(
            tree.contains(selected) && !tree.contains(rejected),
            "{tree}"
        );
    }
    Ok(())
}

// The leaf file does not directly import or name the binary class. Its
// parent resolves the dependency using the parent's own import scope.
#[tokio::test]
async fn member_inspections_follow_source_parents_into_the_active_jar() -> Result<()> {
    let Some(home) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let temp = tempfile::tempdir()?;
    library(&home, &temp.path().join("lib/storage.jar"), "Exception")?;
    let source = r#"package client;
final class Leaf extends Middle {
    protected String data;
    protected void configure(String name) {data=name;}
    protected void configure(int count) {}
}
"#;
    fs::write(temp.path().join("Leaf.java"), source)?;
    let base = temp.path().join("Middle.java");
    for (import, parent, expected) in [
        ("ext.*", "Storage", vec![3, 5]),
        ("ext.Storage", "Storage", vec![3, 5]),
        ("ext.*", "Missing", vec![]),
    ] {
        fs::write(
            &base,
            format!("package client; import {import}; class Middle extends {parent} {{}}"),
        )?;
        let e = open(temp.path())?;
        let out = e
            .call(
                "get_file_problems",
                json!({"filePath":"Leaf.java","errorsOnly":false}),
                Default::default(),
            )
            .await?;
        let actual = out["errors"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| {
                row["description"] == "Class member declared 'protected' in 'final' class"
            })
            .map(|row| row["line"].as_u64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "{import} {parent}: {out}");
    }
    Ok(())
}
