use super::spring::open;
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::fs;

const TOOL: &str = "validate_changes";
#[tokio::test]
async fn static_validation_distinguishes_syntax_errors_from_unexamined_changes() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path();
    fs::write(
        root.join("App.java"),
        "class App { int value() { return 4; } }\n",
    )?;
    fs::write(root.join("notes.txt"), "Release notes")?;
    let e = open(root)?;
    let input = json!({"filePaths":["App.java","App.java"]});
    let ok = e.call(TOOL, input.clone(), Default::default()).await?;
    assert_eq!(ok["status"], "passed", "{ok}");
    assert_eq!(ok["analysis"]["checked"], 1);
    assert_eq!(ok["build"]["status"], "notRequested");
    assert_eq!(ok["tests"]["status"], "notRequested");
    let missed = e
        .call(
            TOOL,
            json!({"filePaths":["notes.txt","old.java"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(missed["status"], "incomplete", "{missed}");
    assert_eq!(missed["analysis"]["checked"], 0);
    assert_eq!(
        missed["analysis"]["unexamined"],
        json!(["notes.txt", "old.java"])
    );
    let plain = e
        .call(TOOL, json!({"filePaths":["notes.txt"]}), Default::default())
        .await?;
    assert_eq!(plain["status"], "incomplete", "{plain}");
    assert_eq!(plain["analysis"]["checked"], 0);
    let batch = e
        .call(
            "lint_files",
            json!({"files":["notes.txt"]}),
            Default::default(),
        )
        .await?;
    assert!(
        batch["items"][0]["notAnalyzedReason"].is_string(),
        "{batch}"
    );
    assert_eq!(
        missed["analysis"]["unexamined"].as_array().unwrap().len(),
        2
    );
    fs::write(
        root.join("App.java"),
        "class App { int value( { return 4; } }\n",
    )?;
    let broken = e.call(TOOL, input, Default::default()).await?;
    assert_eq!(broken["status"], "failed", "{broken}");
    assert_eq!(broken["analysis"]["issues"][0]["filePath"], "App.java");
    assert!(broken["analysis"]["issues"][0].get("lineText").is_none());
    Ok(())
}
#[tokio::test]
async fn read_profile_and_allowlist_also_restrict_delegated_build_and_test_stages() -> Result<()> {
    let d = tempfile::tempdir()?;
    fs::write(d.path().join("App.java"), "class App {}")?;
    let limited = Config {
        enhanced: true,
        profile: Profile::Development,
        allow_tools: vec![TOOL.into(), "execute_tool".into()],
        ..Default::default()
    };
    for e in [
        open(d.path())?,
        Engine::new(&[d.path().to_owned()], limited)?,
    ] {
        let desc = e
            .descriptors()
            .into_iter()
            .find(|v| v["name"] == TOOL)
            .expect("public tool");
        assert_eq!(desc["annotations"]["readOnlyHint"], true);
        for flag in ["build", "runTests"] {
            assert!(desc["inputSchema"]["properties"].get(flag).is_none());
            let mut a = json!({"filePaths":["App.java"]});
            a[flag] = json!(true);
            assert!(e.call(TOOL, a, Default::default()).await.is_err());
            assert!(
                e.call(
                    "execute_tool",
                    json!({"command":format!("validate_changes --symbolFqn App --{flag} true")}),
                    Default::default()
                )
                .await
                .is_err()
            );
        }
    }
    Ok(())
}

#[tokio::test]
#[cfg(unix)]
async fn failures_block_later_steps_and_concurrent_edits_invalidate_the_result() -> Result<()> {
    let d = tempfile::tempdir()?;
    let root = d.path();
    let file = root.join("App.java");
    let wrapper = root.join("mvnw");
    fs::write(
        root.join("pom.xml"),
        "<project><artifactId>demo</artifactId></project>",
    )?;
    fs::write(&file, "class App { int x( {return 2;} }")?;
    fs::write(
        &wrapper,
        "#!/bin/sh\ntouch ran\necho '[ERROR] App.java:[1,20] cannot find symbol'\nexit 1\n",
    )?;
    let e = Engine::new(
        &[root.to_owned()],
        Config {
            enhanced: true,
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let a = json!({"filePaths":["App.java"],"build":true,"runTests":true});
    let invalid = e.call(TOOL, a.clone(), Default::default()).await?;
    assert_eq!(invalid["status"], "failed");
    assert!(!root.join("ran").exists());
    fs::write(&file, "class App { int x() { return 2; } }")?;
    let failed = e.call(TOOL, a.clone(), Default::default()).await?;
    assert_eq!(failed["build"]["status"], "failed", "{failed}");
    assert_eq!(failed["build"]["problems"][0]["file"], "App.java");
    assert_eq!(failed["tests"]["status"], "blocked");
    fs::write(
        &wrapper,
        "#!/bin/sh\necho '// changed externally' >>App.java\n",
    )?;
    let stale = e.call(TOOL, a.clone(), Default::default()).await?;
    assert_eq!(stale["status"], "stale", "{stale}");
    assert_eq!(stale["changedDuringValidation"], json!(["App.java"]));
    assert_eq!(stale["tests"]["status"], "blocked");
    assert!(fs::read_to_string(file)?.contains("changed externally"));
    fs::write(&wrapper, "#!/bin/sh\nexit 0\n")?;
    let none = e.call(TOOL, a, Default::default()).await?;
    assert_eq!(none["build"]["status"], "passed");
    assert_eq!(none["tests"]["status"], "noTests");
    assert_eq!(none["status"], "incomplete");
    Ok(())
}
