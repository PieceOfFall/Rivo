use super::spring::open;
use anyhow::Result;
use serde_json::json;
use std::fs;

const TOOL: &str = "diagnose_failure";
fn fixture() -> Result<tempfile::TempDir> {
    let d = tempfile::tempdir()?;
    for package in ["a", "b"] {
        let dir = d.path().join(format!("src/main/java/{package}"));
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("Prices.java"),
            format!("package {package};\n")
                + r#"public class Prices {
    public int amount(int i){
        return 15/i;
    }
    public int amount(String key){
        return Integer.valueOf(key);
    }
    static class Adapter { int calculate(){ return new Prices().amount(0); } }
}
"#,
        )?;
    }
    Ok(d)
}
#[tokio::test]
async fn nested_exceptions_choose_the_deepest_source_frame_without_echoing_secrets() -> Result<()> {
    let dir = fixture()?;
    let e = open(dir.path())?;
    let trace = r#"Exception in thread "main" java.lang.IllegalArgumentException: token=secretValue
    at b.Prices$Adapter.calculate(Prices.java:9)
Caused by: java.lang.ArithmeticException: / by zero
    at java.base/java.lang.Math.divideExact(Math.java:993)
    at a.Prices.amount(Prices.java:4)
    at a.Prices$Adapter.calculate(Prices.java:9)
    ... 1 more
Suppressed: java.io.IOException: secretValue
    at a.Prices.amount(Prices.java:7)
"#;
    let result = e
        .call(TOOL, json!({"log":trace}), Default::default())
        .await?;
    assert_eq!(result["kind"], "exception", "{result}");
    assert_eq!(result["exception"], "java.lang.ArithmeticException");
    assert_eq!(result["primary"]["symbol"], "a.Prices.amount(int)");
    assert_eq!(result["primary"]["filePath"], "src/main/java/a/Prices.java");
    assert_eq!(result["primary"]["line"], 4);
    assert_eq!(
        result["frames"][1]["symbol"],
        "a.Prices.Adapter.calculate()"
    );
    assert!(!result.to_string().contains("secretValue"));
    assert_eq!(result["externalFrames"], 1);
    Ok(())
}
#[tokio::test]
async fn compiler_messages_are_mapped_to_declarations_and_paths_do_not_escape_the_root()
-> Result<()> {
    let dir = fixture()?;
    let e = open(dir.path())?;
    let file = "src/main/java/a/Prices.java";
    let path = dir.path().join(file);
    fs::write(
        dir.path().join("errors.log"),
        format!(
            "\x1b[31m[ERROR] {}:[7,16] cannot find symbol\x1b[0m\n[ERROR] /etc/Hidden.java:[1,3] secretValue\n",
            path.display()
        ),
    )?;
    let r = e
        .call(TOOL, json!({"filePath":"errors.log"}), Default::default())
        .await?;
    assert_eq!(r["kind"], "compiler", "{r}");
    assert_eq!(r["primary"]["column"], 16);
    assert_eq!(r["primary"]["line"], 7);
    assert_eq!(r["primary"]["symbol"], "a.Prices.amount(String)");
    assert_eq!(r["diagnostics"][0]["category"], "unresolvedSymbol");
    assert!(!r.to_string().contains("secretValue"));
    assert!(!r.to_string().contains("/etc/"));
    let j=e.call(TOOL,json!({"log":format!("{file}:4: error: incompatible types: Integer cannot be converted to String\n    x\n    ^")}),Default::default()).await?;
    assert_eq!(j["primary"]["column"], 5);
    assert_eq!(j["diagnostics"][0]["category"], "incompatibleTypes");
    let u = e
        .call(TOOL, json!({"log":"BUILD SUCCESSFUL"}), Default::default())
        .await?;
    assert_eq!(u["kind"], "unknown");
    assert!(u["primary"].is_null());
    for a in [
        json!({"log":"", "filePath":"errors.log"}),
        json!({"filePath":"../x"}),
        json!({}),
        json!({"log":"x","limit":0}),
    ] {
        assert!(e.call(TOOL, a, Default::default()).await.is_err());
    }
    Ok(())
}
#[tokio::test]
async fn locate_kotlin_file_facades_and_never_guess_an_external_class_by_file_name() -> Result<()> {
    let dir = fixture()?;
    fs::write(
        dir.path().join("Entry.kt"),
        "package app\nfun entry() {\n error(\"oops\")\n}\n",
    )?;
    let e = open(dir.path())?;
    let trace = "java.lang.IllegalStateException: failure\n at external.Prices.amount(Prices.java:4)\n at app.EntryKt.entry(Entry.kt:3)\n";
    let r = e
        .call(TOOL, json!({"log":trace,"limit":1}), Default::default())
        .await?;
    assert_eq!(r["primary"]["filePath"], "Entry.kt", "{r}");
    assert_eq!(r["primary"]["line"], 3);
    assert_eq!(r["externalFrames"], 1);
    let mismatched = "java.lang.RuntimeException: failure\n at a.Prices.amount(Prices.java:4000)";
    let m = e
        .call(TOOL, json!({"log":mismatched}), Default::default())
        .await?;
    assert!(m["primary"].is_null(), "{m}");
    Ok(())
}

#[tokio::test]
async fn simple_java_exception_names_and_suppressed_chains_keep_the_original_root_cause()
-> Result<()> {
    let dir = fixture()?;
    let e = open(dir.path())?;
    let log = "Exception in thread \"main\" java.lang.Exception: caller\n    at b.Prices.amount(Prices.java:4)\n    Suppressed: java.lang.UnsupportedOperationException: discard\n        at a.Prices.amount(Prices.java:7)\n    Caused by: java.io.IOException: discard\n        at a.Prices.amount(Prices.java:7)\nCaused by: java.lang.Error: inner\n    at a.Prices.amount(Prices.java:4)\n";
    let r = e.call(TOOL, json!({"log":log}), Default::default()).await?;
    assert_eq!(
        r["causes"],
        json!(["java.lang.Exception", "java.lang.Error"]),
        "{r}"
    );
    assert_eq!(r["frames"].as_array().unwrap().len(), 2);
    assert_eq!(r["primary"]["symbol"], "a.Prices.amount(int)");
    Ok(())
}
