//! Compare the compact declaration view with classfile annotation targets.
use super::{annotations, open};
use anyhow::{Context, Result, ensure};
use rivo_engine::Engine;
use serde_json::{Value, json};
use std::{fs, sync::Arc};

const CLIENT: &str = r#"class Client {
    String name(String s){ return api.Rules.lookup(s); }
    String copy(String s){ return api.Rules.copy(s); }
    void accept(String s){ api.Rules.accept(s,null); }
    int field(){ return api.Rules.LEGACY; }
    int old(String s){ return api.Rules.old(s); }
    int normal(){ return api.Rules.old(1); }
    int run(){ return api.Legacy.run(); }
    int array(){ return api.Arrays.rows().length; }
    int items(){ return api.Arrays.items().size(); }
    String text(String s){ return api.Arrays.text(s); }
}"#;

const METADATA: &str = r#"class Client {
    String symbol(){ return lib.Values.SYMBOL; }
    int variable(){ return lib.Values.VARIABLE; }
    long offset(){ return lib.Values.OFFSET; }
    int many(lib.Service s){ return s.many("x"); }
    void hide(lib.Service s){ s.hidden(); }
    Object nested(lib.Service s){ return s.nested(); }
    int sync(int x){ return lib.Service.twice(x); }
    double other(double x){ return lib.Service.twice(x); }
    Object create(){ return new lib.Service(); }
}"#;

async fn at(engine: &Arc<Engine>, line: usize, token: &str) -> Result<Value> {
    lookup(engine, CLIENT, line, token).await
}

async fn metadata(engine: &Arc<Engine>, line: usize, token: &str) -> Result<Value> {
    lookup(engine, METADATA, line, token).await
}

async fn lookup(engine: &Arc<Engine>, client: &str, line: usize, token: &str) -> Result<Value> {
    let source = client.lines().nth(line - 1).unwrap();
    let column = source.rfind(token).context("missing token")? + 1;
    engine
        .call(
            "get_symbol_info",
            json!({"filePath":"Client.java","line":line,"column":column}),
            Default::default(),
        )
        .await
}

fn snippet(v: &Value) -> &str {
    v["symbolInfo"]["declarationText"].as_str().unwrap()
}

#[tokio::test]
async fn annotated_declaration_offsets_include_prior_fields_and_methods() -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    annotations::fixture(&jdk, root.path())?;
    fs::write(root.path().join("Client.java"), CLIENT)?;
    let engine = open(root.path())?;
    let v = at(&engine, 2, "lookup").await?;
    assert_eq!(v["symbolInfo"]["declarationLine"], 17, "{v}");
    assert_eq!(
        snippet(&v),
        "<…>\n    @org.jetbrains.annotations.Nullable\n    public static native java.lang.String lookup(java.lang.String key);\n\n<…>"
    );
    assert!(!v["documentation"].as_str().unwrap().contains("native"));
    let v = at(&engine, 3, "copy").await?;
    ensure!(
        snippet(&v)
            .contains("@org.jetbrains.annotations.Contract(value = \"_ -> param1\", pure = true)"),
        "{v}"
    );
    let v = at(&engine, 4, "accept").await?;
    ensure!(snippet(&v).contains("accept(@org.jetbrains.annotations.NotNull java.lang.String key, @org.jetbrains.annotations.Nullable java.lang.String label)"),"{v}");
    let v = at(&engine, 5, "LEGACY").await?;
    assert_eq!(v["symbolInfo"]["declarationLine"], 12);
    ensure!(
        snippet(&v).contains("public static final int LEGACY = 1;"),
        "{v}"
    );
    ensure!(
        v["documentation"].as_str().unwrap().contains("LEGACY = 1"),
        "{v}"
    );
    for (line, token, number) in [(6, "old", 62), (8, "Legacy", 11)] {
        let v = at(&engine, line, token).await?;
        assert_eq!(v["symbolInfo"]["declarationLine"], number);
        ensure!(
            snippet(&v).contains("* @deprecated") && snippet(&v).contains("@java.lang.Deprecated"),
            "{v}"
        );
        ensure!(
            v["documentation"]
                .as_str()
                .unwrap()
                .contains("psi_element://java.lang.Deprecated"),
            "{v}"
        );
    }
    let v = at(&engine, 7, "old").await?;
    assert_eq!(v["symbolInfo"]["declarationLine"], 64);
    ensure!(!v.to_string().contains("Deprecated"), "{v}");
    Ok(())
}

#[tokio::test]
async fn type_use_annotations_stay_inside_the_selected_type_argument_or_dimension() -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    annotations::fixture(&jdk, root.path())?;
    fs::write(root.path().join("Client.java"), CLIENT)?;
    let engine = open(root.path())?;
    for (line, token, expected) in [
        (
            9,
            "rows",
            "java.lang.String[] @org.jspecify.annotations.Nullable [] rows()",
        ),
        (
            10,
            "items",
            "java.util.List<java.lang.@org.jspecify.annotations.Nullable String> items()",
        ),
        (
            11,
            "text",
            "java.lang.@org.jspecify.annotations.NonNull String text(java.lang.@org.jspecify.annotations.NonNull String s)",
        ),
    ] {
        let v = at(&engine, line, token).await?;
        ensure!(snippet(&v).contains(expected), "{v}");
    }
    Ok(())
}

#[tokio::test]
async fn constant_values_and_documented_attributes_match_the_binary_declarations() -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    annotations::navigation(&jdk, root.path(), false)?;
    fs::write(root.path().join("Client.java"), METADATA)?;
    let engine = open(root.path())?;
    for (line, token, expected) in [
        (2, "SYMBOL", r#"SYMBOL = "\u0000\uD83D\uDE00""#),
        (3, "VARIABLE", "int VARIABLE;"),
        (4, "OFFSET", "long OFFSET = 4294967301L;"),
        (
            7,
            "nested",
            "java.util.Map<java.lang.String,java.util.List<? extends java.lang.@lib.Check Number>> nested()",
        ),
    ] {
        let v = metadata(&engine, line, token).await?;
        ensure!(snippet(&v).contains(expected), "{v}");
    }
    let v = metadata(&engine, 5, "many").await?;
    let doc = v["documentation"].as_str().unwrap();
    ensure!(
        doc.contains("psi_element://lib.Api")
            && doc.contains("psi_element://java.lang.annotation.RetentionPolicy#RUNTIME")
            && doc.contains(r#"tags = {"one","two"}"#),
        "{doc}"
    );
    let v = metadata(&engine, 6, "hidden").await?;
    ensure!(
        snippet(&v).contains("@lib.Internal")
            && !v["documentation"].as_str().unwrap().contains("Internal"),
        "{v}"
    );
    for (line, modifier) in [(8, "synchronized"), (9, "strictfp")] {
        let v = metadata(&engine, line, "twice").await?;
        let doc = v["documentation"].as_str().unwrap();
        ensure!(
            snippet(&v).contains(modifier)
                && !doc.contains(modifier)
                && doc.contains("Contract(pure = true)"),
            "{v}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_present_but_undocumented_contract_hides_only_its_inferred_annotations() -> Result<()> {
    let Some(jdk) = rivo_toolchain::jdk::java_home() else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    annotations::navigation(&jdk, root.path(), true)?;
    fs::write(root.path().join("Client.java"), METADATA)?;
    let engine = open(root.path())?;
    for (line, token) in [(8, "twice"), (9, "twice"), (10, "Service")] {
        let v = metadata(&engine, line, token).await?;
        let doc = v["documentation"].as_str().unwrap();
        ensure!(
            !doc.contains("Contract(") && doc.contains("lib.Service"),
            "{v}"
        );
        if line == 8 {
            ensure!(doc.contains("psi_element://lib.Api"), "{v}")
        }
    }
    Ok(())
}
