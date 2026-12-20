//! Compare Java 8 dispatch, constructor and JDK edges at the public MCP boundary.
mod anonymous;
mod attachments;
mod candidates;
mod chains;
mod constructors;
mod depth;
mod dispatch;
mod handles;
mod identity;
mod inference;
mod patterns;
mod raw;
mod receivers;
mod reflection;
mod sdk;
mod snippets;
use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::{Value, json};
use std::{fs, sync::Arc};

fn graph() -> Result<(tempfile::TempDir, Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(
        root.join("Names.java"),
        r#"package example;
import java.util.Locale;
interface Names { String make(String value); }
class Display implements Names {
    public String make(String value) { return clean(value); }
    public String make(int id) { return make(String.valueOf(id)); }
    private String clean(String s) { return s.trim().toUpperCase(Locale.ROOT); }
    public static void main(String[] args) {
        Display d = new Display();
        System.out.println(d.make("Ada"));
        System.out.println(d.make(42));
    }
}
class Caller {
    String use(Names names) { return names.make("a") + names.make("b"); }
}
class Child extends Display { int calculate() { return 1; } }
class WithConstructor {
    WithConstructor(int n) { consume(n); }
    void consume(int n) {}
}
"#,
    )?;
    let e = Engine::new(&[root.to_owned()], Config::default())?;
    Ok((dir, e))
}

async fn calls(e: &Arc<Engine>, name: &str, direction: &str, extra: Value) -> Result<String> {
    let mut args = json!({"symbolFqn":name,"analysisKind":direction,"depth":2});
    args.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let result = e.call("analyze_calls", args, Default::default()).await?;
    Ok(result.as_str().unwrap().to_owned())
}
const OUT: &str = "OUTGOING_CALLS";
const IN: &str = "INCOMING_CALLS";

#[tokio::test]
async fn implicit_constructors_only_link_to_initializers_and_superclasses() -> Result<()> {
    let (dir, e) = graph()?;
    let tree = calls(&e, "example.Child", OUT, json!({})).await?;
    assert!(tree.contains(r#"treePath=["example.Display()"]"#), "{tree}");
    assert!(
        !tree.contains("main(") && !tree.contains("calculate(") && !tree.contains("make("),
        "{tree}"
    );
    let next = calls(
        &e,
        "example.Child()",
        OUT,
        json!({"treePath":["example.Display()"]}),
    )
    .await?;
    assert!(
        next.starts_with("└─ + Display()") || next.starts_with("└─ Display()"),
        "{next}"
    );
    let tree = calls(&e, "example.Display", IN, json!({})).await?;
    assert!(tree.contains("main(String[])"), "{tree}");
    let strict = calls(
        &e,
        "example.WithConstructor.WithConstructor(int)",
        OUT,
        json!({}),
    )
    .await?;
    assert!(strict.contains("consume(int)"), "{strict}");
    let enhanced = Engine::new(
        &[dir.path().to_owned()],
        Config {
            enhanced: true,
            ..Default::default()
        },
    )?;
    let ctor = calls(&enhanced, "example.WithConstructor(int)", OUT, json!({})).await?;
    assert!(ctor.contains("consume(int)"), "{ctor}");
    Ok(())
}

#[tokio::test]
async fn interface_hierarchy_resolves_both_reference_kinds_without_sibling_overloads() -> Result<()>
{
    let (_d, e) = graph()?;
    let outgoing = calls(&e, "example.Names.make", OUT, json!({})).await?;
    assert!(
        outgoing.contains(r#"treePath=["example.Display.make(String)"]"#),
        "{outgoing}"
    );
    assert!(outgoing.contains("clean(String)"), "{outgoing}");
    assert!(!outgoing.contains("make(int)"), "{outgoing}");
    for q in [
        "example.Display.make(java.lang.String)",
        "example.Names.make",
        "example.Display.make(String)",
    ] {
        let incoming = calls(&e, q, IN, json!({"depth":1})).await?;
        assert!(
            incoming.contains("use(Names) [2 usages") && incoming.contains("main(String[])"),
            "{incoming}"
        );
    }
    let integer = calls(&e, "example.Display.make(int)", IN, json!({})).await?;
    assert!(
        integer.contains("main(String[])") && !integer.contains("use(Names)"),
        "{integer}"
    );
    Ok(())
}

#[tokio::test]
async fn call_errors_distinguish_non_callables_ambiguity_and_bad_pages() -> Result<()> {
    let (_d, e) = graph()?;
    for q in ["example.Names", "example.Missing.method"] {
        let error = calls(&e, q, OUT, json!({})).await.unwrap_err().to_string();
        assert!(
            error.starts_with("No callable symbol found for symbolFqn"),
            "{error}"
        );
    }
    let ambiguous = calls(&e, "example.Display.make", OUT, json!({}))
        .await
        .unwrap_err()
        .to_string();
    assert!(ambiguous.starts_with("Ambiguous symbolFqn"), "{ambiguous}");
    assert!(
        ambiguous.contains("make(String value): String of class example.Display (make(String))"),
        "{ambiguous}"
    );
    assert!(
        ambiguous.contains("symbolFqn: example.Display.make(int)"),
        "{ambiguous}"
    );
    for (extra, message) in [
        (json!({"maxChildren":0}), "maxChildren must be positive"),
        (json!({"maxNodes":0}), "maxNodes must be positive"),
        (
            json!({"childOffset":-1}),
            "childOffset must not be negative",
        ),
        (json!({"depth":-1}), "depth must not be negative"),
        (
            json!({"treePath":["example.Display"]}),
            "treePath component not found under []. Copy treePath values exactly from a previous analyze_calls result.",
        ),
    ] {
        assert_eq!(
            calls(&e, "example.Display.main", OUT, extra)
                .await
                .unwrap_err()
                .to_string(),
            message
        );
    }
    Ok(())
}

#[tokio::test]
async fn library_return_types_resolve_nested_overloads_and_sdk_edges_are_followable() -> Result<()>
{
    let Some(sdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let (_d, e) = graph()?;
    let root = "example.Display.main(java.lang.String[])";
    let tree = calls(&e, root, OUT, json!({})).await?;
    assert!(tree.contains("println(String) [2 usages"), "{tree}");
    assert!(tree.contains("java.lang.String.valueOf(int)"), "{tree}");
    assert!(
        tree.contains(r#"["example.Display.make(int)","example.Display.make(String)"]"#),
        "{tree}"
    );
    let nested = calls(
        &e,
        root,
        OUT,
        json!({"treePath":["example.Display.make(int)","java.lang.String.valueOf(int)"]}),
    )
    .await?;
    assert_eq!(nested.lines().count(), 1, "{nested}");
    assert!(nested.starts_with("└─ valueOf(int)"), "{nested}");
    if sdk.join("src.zip").is_file() && sdk.join("jre/lib/rt.jar").is_file() {
        assert!(tree.contains("src.zip!/java/lang/String.java"), "{tree}");
        assert!(
            tree.contains("jre/lib/rt.jar!/java/lang/Object.class"),
            "{tree}"
        );
    }
    let norm = calls(&e, "example.Display.clean", OUT, json!({})).await?;
    assert!(
        norm.contains("java.lang.String.toUpperCase(Locale)")
            && norm.contains("java.lang.String.trim()"),
        "{norm}"
    );
    let platform = calls(&e, "java.lang.String.trim", OUT, json!({})).await?;
    assert_eq!(platform.lines().count(), 1, "{platform}");
    // Project-only searches must not retain library declarations from a query.
    let result = e
        .call(
            "search_symbol",
            json!({"q":"java.lang.String.trim"}),
            Default::default(),
        )
        .await?;
    assert_eq!(result, json!({"items":[]}));
    Ok(())
}
