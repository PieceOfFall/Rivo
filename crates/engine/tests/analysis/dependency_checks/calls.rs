use super::{USER, errors, expected, library, messages, open};
use anyhow::{Context, Result};
use serde_json::json;
use std::fs;

#[tokio::test]
async fn bytecode_only_throws_follow_the_selected_overload_and_archive_revision() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let jar = dir.path().join("lib/storage.jar");
    library(&jdk, &jar, "Exception")?;
    fs::write(dir.path().join("Example.java"), USER)?;
    let e = open(dir.path())?;
    assert_eq!(errors(&e, "Example.java").await?, expected(true));
    let local = e
        .call("search_symbol", json!({"q":"Storage"}), Default::default())
        .await?;
    assert!(local["items"].as_array().unwrap().is_empty(), "{local}");
    library(&jdk, &jar, "RuntimeException")?;
    assert_eq!(errors(&e, "Example.java").await?, expected(false));
    library(&jdk, &jar, "Exception")?;
    let report = e
        .call(
            "lint_files",
            json!({"files":["Example.java"],"min_severity":"error"}),
            Default::default(),
        )
        .await?;
    let problems = report["items"][0]["problems"]
        .as_array()
        .context("missing binary diagnostics")?;
    assert_eq!(messages(problems)?, expected(true));
    Ok(())
}

#[tokio::test]
async fn generic_method_and_class_exceptions_use_arguments_instead_of_erasure() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    library(&jdk, &dir.path().join("libs/store.jar"), "Exception")?;
    fs::write(
        dir.path().join("Generics.java"),
        r#"import ext.Storage;
import ext.Storage.Action;
class Generics {
    void report(){ Storage.fail(new java.io.IOException()); }
    void unchecked(){ Storage.fail(new IllegalArgumentException()); }
    void covered() throws java.io.IOException { Storage.fail(new java.io.IOException()); }
    void generic(Action<java.text.ParseException> a){ a.run(); }
    void safe(Action<RuntimeException> a){ a.run(); }
}
"#,
    )?;
    let e = open(dir.path())?;
    assert_eq!(
        errors(&e, "Generics.java").await?,
        vec![
            (4, "Unhandled exception: java.io.IOException".into()),
            (7, "Unhandled exception: java.text.ParseException".into()),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn chained_and_fully_qualified_calls_follow_return_and_parent_classes() -> Result<()> {
    let Some(jdk) = rivo_toolchain::commands::java_home() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    library(&jdk, &dir.path().join("lib/store.jar"), "Exception")?;
    for (n, (imports, receiver)) in [
        ("import ext.*;", "Storage"),
        ("", "ext.Storage"),
        ("import static ext.Storage.*;", ""),
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("Chain{n}.java");
        let receiver = if receiver.is_empty() {
            String::new()
        } else {
            format!("{receiver}.")
        };
        fs::write(
            dir.path().join(&path),
            format!(
                r#"{imports}
class Chain{n} {{
    void run(){{{receiver}connect().send();}}
    void safe() throws ext.Failure {{{receiver}connect().send();}}
}}
"#
            ),
        )?;
        let e = open(dir.path())?;
        assert_eq!(
            errors(&e, &path).await?,
            vec![(3, "Unhandled exception: ext.Failure".into())],
            "{path}"
        );
    }
    Ok(())
}
