//! Quick documentation for a Java 8 class with no source attachment.
use super::{USER, library, open};
use anyhow::{Context, Result};
use rivo_engine::Engine;
use serde_json::{Value, json};
use std::{fs, sync::Arc};

async fn at(e: &Arc<Engine>, line: usize, needle: &str) -> Result<Value> {
    let source = USER.lines().nth(line - 1).unwrap();
    let column = source.find(needle).context("No such token")? + 1;
    e.call(
        "get_symbol_info",
        json!({"filePath":"Example.java","line":line,"column":column}),
        Default::default(),
    )
    .await
}

#[tokio::test]
async fn strict_documentation_selects_the_binary_overload_and_reports_a_declaration_view()
-> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    library(&jdk, &root.join("lib/storage.jar"), "Exception")?;
    fs::write(root.join("Example.java"), USER)?;
    let e = open(root)?;
    let report = at(&e, 6, "fetch").await?;
    let member = &report["symbolInfo"];
    assert_eq!(
        member["declarationFile"], "lib/storage.jar!/ext/Storage.class",
        "{report}"
    );
    assert_eq!(member["name"], "fetch");
    assert_eq!(member["declarationLine"], 12);
    assert_eq!(member["language"], "Java");
    assert_eq!(
        member["declarationText"],
        "<…>\n    public java.lang.String fetch(int i) throws ext.Failure { /* compiled code */ }\n\n<…>"
    );
    let doc = report["documentation"].as_str().unwrap();
    assert!(
        doc.contains("psi_element://ext.Storage")
            && doc.contains("psi_element://ext.Failure")
            && doc.contains("Throws:"),
        "{doc}"
    );
    let text = at(&e, 7, "fetch").await?;
    assert_eq!(text["symbolInfo"]["declarationLine"], 14, "{text}");
    assert!(
        text["symbolInfo"]["declarationText"]
            .as_str()
            .unwrap()
            .contains("fetch(java.lang.String s)"),
        "{text}"
    );
    assert!(
        !text["documentation"].as_str().unwrap().contains("Throws:"),
        "{text}"
    );
    let import = at(&e, 2, "Storage").await?;
    assert_eq!(import["symbolInfo"]["declarationLine"], 7, "{import}");
    let varargs = at(&e, 8, "collect").await?;
    assert!(
        varargs["symbolInfo"]["declarationText"]
            .as_str()
            .unwrap()
            .contains("int..."),
        "{varargs}"
    );
    Ok(())
}

#[tokio::test]
async fn nested_interface_selects_the_bound_java8_method_reference() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    library(&jdk, &root.join("lib/storage.jar"), "Exception")?;
    fs::write(root.join("Example.java"), USER)?;
    let e = open(root)?;
    let interface = at(&e, 12, "Reader").await?;
    assert_eq!(interface["symbolInfo"]["name"], "Reader", "{interface}");
    assert_eq!(
        interface["symbolInfo"]["declarationFile"], "lib/storage.jar!/ext/Storage.class",
        "{interface}"
    );
    assert!(
        interface["symbolInfo"]["declarationText"]
            .as_str()
            .unwrap()
            .contains("java.lang.String get(java.lang.String s);"),
        "{interface}"
    );
    let reference = at(&e, 12, "fetch").await?;
    assert_eq!(reference, at(&e, 7, "fetch").await?);
    Ok(())
}

#[tokio::test]
async fn a_compiled_override_inherits_documentation_from_the_selected_sdk() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    if !jdk.join("src.zip").is_file() && !jdk.join("lib/src.zip").is_file() {
        return Ok(());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    library(&jdk, &root.join("lib/storage.jar"), "Exception")?;
    fs::write(root.join("Example.java"), USER)?;
    let report = at(&open(root)?, 13, "close()").await?;
    let doc = report["documentation"].as_str().unwrap();
    assert!(
        doc.contains("From interface:")
            && doc.contains("Closes this resource")
            && doc.contains("psi_element://java.lang.AutoCloseable#close()")
            && doc.contains("psi_element://java.io.IOException"),
        "{report}"
    );
    Ok(())
}

#[tokio::test]
async fn a_static_import_without_arguments_cannot_select_a_binary_overload() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    library(&jdk, &root.join("lib/storage.jar"), "Exception")?;
    fs::write(root.join("Example.java"), USER)?;
    assert_eq!(
        at(&open(root)?, 3, "collect").await?,
        json!({"documentation":""})
    );
    let e = super::super::spring::open(root)?;
    let error = at(&e, 3, "collect").await.unwrap_err();
    assert!(error.to_string().contains("Ambiguous"), "{error}");
    Ok(())
}
