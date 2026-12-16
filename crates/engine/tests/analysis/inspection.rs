use anyhow::Result;
use rivo_engine::{Config, Engine};
use serde_json::json;
use std::fs;

#[tokio::test]
async fn inspection_distinguishes_errors_from_warnings_and_lints_without_running_code() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let src = r#"import java.util.List;
class Hello {
  private int unused;
  int number() { return "wrong"; }
  String valid() { return "hello"; }
}
"#;
    fs::write(dir.path().join("Hello.java"), src)?;
    fs::write(dir.path().join("Broken.java"), "class Broken { int x = ; }")?;
    fs::write(dir.path().join("config.json"), "{\"msg\":}")?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    let result = e
        .call(
            "get_file_problems",
            json!({"filePath":"Hello.java"}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["errors"].as_array().unwrap().len(), 1, "{result}");
    let first = &result["errors"][0];
    assert_eq!(first["severity"], "ERROR");
    assert_eq!(first["line"], 4);
    assert_eq!(first["lineContent"], "  int number() { return \"wrong\"; }");
    assert!(first["description"].as_str().unwrap().contains("String"));
    // Enhanced batches also report unanalyzed paths to project-wide callers.
    let all_files = Engine::new(
        &[dir.path().into()],
        Config {
            enhanced: true,
            ..Config::default()
        },
    )?;
    let batch = all_files
        .call(
            "lint_files",
            json!({"files":["Hello.java","./Hello.java","Broken.java","config.json","none.kt"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(batch["items"].as_array().unwrap().len(), 4);
    let first = batch["items"][0]["problems"].as_array().unwrap();
    assert!(
        first
            .iter()
            .any(|r| r["inspectionId"] == "UnusedImport"
                && r["lineText"] == "import java.util.List;"),
        "{batch}"
    );
    for row in [1, 2] {
        assert_eq!(batch["items"][row]["problems"][0]["severity"], "ERROR");
    }
    assert!(batch["items"][3]["notAnalyzedReason"].is_string());
    let only_errors = e
        .call(
            "lint_files",
            json!({"files":["Hello.java"],"min_severity":"error"}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        only_errors["items"][0]["problems"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    Ok(())
}

#[tokio::test]
async fn checks_duplicate_signature_public_class_and_profile_suppressions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::create_dir_all(dir.path().join(".idea/inspectionProfiles"))?;
    fs::write(
        dir.path()
            .join(".idea/inspectionProfiles/Project_Default.xml"),
        r#"<component><profile><inspection_tool class="UnusedImport" enabled="false" level="WARNING"/></profile></component>"#,
    )?;
    fs::write(
        dir.path().join("Different.java"),
        r#"import java.util.Map;
public class Actual {
  void f(String s) {}
  void f(String other) {}
}"#,
    )?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    let result = e
        .call(
            "get_file_problems",
            json!({"filePath":"Different.java","errorsOnly":false}),
            Default::default(),
        )
        .await?;
    let list = result["errors"].as_array().unwrap();
    assert!(
        list.iter()
            .any(|i| i["line"] == 2 && i["description"].as_str().unwrap().contains("Actual.java"))
    );
    assert!(list.iter().any(|i| {
        i["line"] == 4
            && i["description"]
                .as_str()
                .unwrap()
                .contains("already defined")
    }));
    assert!(!list.iter().any(|i| i["line"] == 1));
    Ok(())
}

#[tokio::test]
async fn nested_annotation_and_constructor_qualifiers_are_live_imports() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Config.java"),
        "import lib.ComponentScan;\nimport java.util.concurrent.ThreadPoolExecutor;\n@ComponentScan.Filter\nclass Config { Object make(){return new ThreadPoolExecutor.CallerRunsPolicy();} }",
    )?;
    let e = Engine::new(
        &[root.path().into()],
        Config {
            enhanced: true,
            ..Config::default()
        },
    )?;
    let problems = e
        .call(
            "lint_files",
            json!({"files":["Config.java"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(problems["items"][0]["problems"], json!([]));
    Ok(())
}

#[tokio::test]
async fn strict_batch_reports_only_files_with_findings_and_rejects_missing_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("Ok.java"), "class Ok {}\n")?;
    fs::write(dir.path().join("Broken.java"), "class Broken { int a=; }\n")?;
    fs::create_dir(dir.path().join("src"))?;
    let roots = [dir.path().to_owned()];
    let e = Engine::new(&roots, Config::default())?;
    let run = |args| e.call("lint_files", args, Default::default());
    let findings =
        run(json!({"files":["Ok.java","Broken.java","./Ok.java"],"min_severity":"error"})).await?;
    assert_eq!(findings["items"].as_array().unwrap().len(), 1, "{findings}");
    assert_eq!(findings["items"][0]["filePath"], "Broken.java");
    assert_eq!(
        run(json!({"files":["Ok.java"],"min_severity":"error"})).await?,
        json!({"items":[]})
    );
    for (args, message) in [
        (json!({"files":[]}), "files must contain at least one path"),
        (json!({"files":["src"]}), "Not a file: src"),
        (
            json!({"files":["Ok.java","Absent.java"]}),
            "File not found: Absent.java",
        ),
        (
            json!({"files":["Ok.java"],"min_severity":"other"}),
            "min_severity must be one of: warning, strong_warning, error",
        ),
    ] {
        assert_eq!(run(args).await.unwrap_err().to_string(), message);
    }
    assert_eq!(
        e.call(
            "get_file_problems",
            json!({"filePath":"Absent.java"}),
            Default::default()
        )
        .await
        .unwrap_err()
        .to_string(),
        "File not found: Absent.java"
    );
    let enhanced = Engine::new(
        &roots,
        Config {
            enhanced: true,
            ..Config::default()
        },
    )?;
    let result = enhanced
        .call(
            "lint_files",
            json!({"files":["Ok.java","Absent.java"],"min_severity":"error"}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["items"][0]["problems"], json!([]));
    assert!(result["items"][1]["notAnalyzedReason"].is_string());
    Ok(())
}
