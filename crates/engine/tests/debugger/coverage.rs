use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::json;
use std::fs;

fn agents_available() -> Result<bool> {
    for name in ["coverage", "jacoco-agent", "jacoco-cli"] {
        if rivo_toolchain::artifacts::optional(name)?.is_none() {
            eprintln!(
                "Run tools/setup/artifacts.py to enable coverage integration tests (missing {name})"
            );
            return Ok(false);
        }
    }
    Ok(true)
}

#[tokio::test]
async fn retained_coverage_matches_reference_line_ranges_and_includes_unloaded_classes()
-> Result<()> {
    if !agents_available()? || rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("src/demo"))?;
    fs::create_dir_all(root.join(".run"))?;
    fs::write(
        root.join("src/demo/Trial.java"),
        include_str!("../../../../tests/fixtures/jvm/Trial.java"),
    )?;
    fs::write(
        root.join("src/demo/A.java"),
        "package demo;\nclass A {\n    /** get message */\n    String msg() { return \"ok\"; }\n    void run() { msg(); msg(); }\n}\n",
    )?;
    fs::write(
        root.join("src/demo/Convert.java"),
        "package demo;\npublic final class Convert {\n    public int triple(int value) {\n        return value * 3;\n    }\n}\n",
    )?;
    fs::write(
        root.join(".run/Trial.run.xml"),
        r#"<component name="ProjectRunConfigurationManager"><configuration name="Trial" type="Application"><option name="MAIN_CLASS_NAME" value="demo.Trial"/><module name="sample"/></configuration></component>"#,
    )?;
    let config = Config {
        profile: Profile::Development,
        ..Default::default()
    };
    let e = Engine::new(&[root.into()], config.clone())?;
    let response=e.call("coverage_run_configuration",json!({"configurationName":"Trial","collectHitCounts":true,"packageNames":["demo"],"timeout":30000,"coverageLoadTimeout":30000}),Default::default()).await?;
    let id = response["runId"].as_str().unwrap().to_string();
    assert_eq!(
        response,
        json!({"runId":id,"sessionId":"Trial","exitCode":0,"output":"0\n2\n4\n6\n","coverageStatus":"loaded"})
    );
    drop(e);
    let reopened = Engine::new(&[root.into()], config)?;
    let status = reopened
        .call(
            "coverage_get_status",
            json!({"runId":id}),
            Default::default(),
        )
        .await?;
    assert_eq!(status, json!({"runId":id,"coverageStatus":"loaded"}));
    let file = reopened
        .call(
            "coverage_get_file",
            json!({"runId":id,"filePath":"src/demo/Trial.java"}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        file,
        json!({"runId":id,"filePath":"src/demo/Trial.java","full":["4-5","8","9"],"partial":["11"],"none":["2","12"],"hits":{"4-5":4,"8":5,"9":4,"11":1}})
    );
    let inactive = reopened
        .call(
            "coverage_get_file",
            json!({"runId":id,"filePath":"src/demo/A.java"}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        inactive,
        json!({"runId":id,"filePath":"src/demo/A.java","full":[],"partial":[],"none":["2","4-5"],"hits":{}})
    );
    let stats = reopened
        .call(
            "coverage_get_stats",
            json!({"runId":id}),
            Default::default(),
        )
        .await?;
    let expected = json!({"totalClasses":3,"coveredClasses":1,"totalMethods":8,"coveredMethods":2,"totalLines":12,"coveredLines":5,"totalBranches":4,"coveredBranches":3});
    assert_eq!(
        stats,
        json!({"runId":id,"results":[{"type":"all","stats":expected}]})
    );
    let selected=reopened.call("coverage_get_stats",json!({"runId":id,"filePaths":["z.java","src/demo/Trial.java"],"packageNames":["demo"],"classNames":["demo.Trial"]}),Default::default()).await?;
    let results = &selected["results"];
    assert_eq!(results[0]["stats"]["totalLines"], 7);
    assert!(results[1]["error"].is_string());
    assert_eq!(results[2]["stats"], expected);
    assert_eq!(results[3]["stats"], results[0]["stats"]);
    let simple=reopened.call("coverage_run_configuration",json!({"filePath":"src/demo/Trial.java","line":7,"collectHitCounts":false,"coverageLoadTimeout":1,"classNames":["demo.Trial"]}),Default::default()).await?;
    assert_eq!(simple["coverageStatus"], "pending");
    assert_eq!(
        simple["message"],
        "Coverage is still loading. Poll coverage_get_status with this run ID."
    );
    assert_eq!(simple["sessionId"], "Trial");
    tokio::time::timeout(std::time::Duration::from_secs(15), async {
        loop {
            let poll = reopened
                .call(
                    "coverage_get_status",
                    json!({"runId":simple["runId"]}),
                    Default::default(),
                )
                .await?;
            match poll["coverageStatus"].as_str() {
                Some("loaded") => break,
                Some("pending") => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
                other => panic!("unexpected status {other:?}"),
            }
        }
        Ok::<(), anyhow::Error>(())
    })
    .await??;
    let file = reopened
        .call(
            "coverage_get_file",
            json!({"runId":simple["runId"],"filePath":"src/demo/Trial.java"}),
            Default::default(),
        )
        .await?;
    assert!(file.get("hits").is_none());
    assert!(file["full"].as_array().unwrap().contains(&json!("8-9")));
    assert_eq!(
        file,
        json!({"runId":simple["runId"],"filePath":"src/demo/Trial.java","full":["4-5","8-9","14"],"partial":["11"],"none":["2","12"]})
    );
    let stats = reopened
        .call(
            "coverage_get_stats",
            json!({"runId":simple["runId"]}),
            Default::default(),
        )
        .await?;
    assert_eq!(
        stats["results"][0]["stats"],
        json!({"totalClasses":1,"coveredClasses":1,"totalMethods":3,"coveredMethods":2,"totalLines":8,"coveredLines":6,"totalBranches":4,"coveredBranches":3})
    );
    let empty = reopened
        .call(
            "coverage_get_file",
            json!({"runId":simple["runId"],"filePath":"src/demo/A.java"}),
            Default::default(),
        )
        .await?;
    assert_eq!(empty["none"], json!([]));
    let timed = reopened
        .call(
            "coverage_run_configuration",
            json!({"configurationName":"Trial","timeout":1,"classNames":["absent.Unknown"]}),
            Default::default(),
        )
        .await?;
    assert!(timed.get("exitCode").is_none());
    assert!(std::path::Path::new(timed["fullOutputPath"].as_str().unwrap()).is_file());
    assert_eq!(timed["coverageStatus"], "loaded");
    let data = reopened
        .call(
            "coverage_get_file",
            json!({"runId":timed["runId"],"filePath":"src/demo/Trial.java"}),
            Default::default(),
        )
        .await?;
    assert_eq!(data["full"], json!([]));
    Ok(())
}

#[tokio::test]
async fn coverage_cannot_be_launched_by_a_read_only_session_and_rejects_foreign_ids() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let e = Engine::new(&[dir.path().into()], Config::default())?;
    assert!(!e.exposed("coverage_run_configuration"));
    assert!(e.exposed("coverage_get_status"));
    let error = e
        .call(
            "coverage_get_status",
            json!({"runId":"invalid"}),
            Default::default(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "Coverage run 'invalid' was not found or has been evicted."
    );
    Ok(())
}

async fn choices_report()
-> Result<Option<(tempfile::TempDir, std::sync::Arc<Engine>, serde_json::Value)>> {
    if !agents_available()? || rivo_toolchain::commands::java_home().is_none() {
        return Ok(None);
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("src/demo"))?;
    fs::write(
        root.join("src/demo/Choices.java"),
        include_str!("../../../../tests/fixtures/jvm/Choices.java"),
    )?;
    let e = Engine::new(
        &[root.into()],
        Config {
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let response = e
        .call(
            "coverage_run_configuration",
            json!({
                  "filePath":"src/demo/Choices.java", "line":21,
                  "collectHitCounts":true,"packageNames":["demo"], "timeout":30000
            }),
            Default::default(),
        )
        .await?;
    assert_eq!(response["coverageStatus"], "loaded", "{response}");
    assert_eq!(response["exitCode"], 0, "{response}");
    Ok(Some((dir, e, response["runId"].clone())))
}

#[tokio::test]
async fn coverage_counts_unvisited_jumps_and_switch_keys() -> Result<()> {
    let Some((_dir, e, id)) = choices_report().await? else {
        return Ok(());
    };
    let result=e.call("coverage_get_stats",json!({"runId":id,
          "classNames":["demo.Choices"],"packageNames":["demo"], "filePaths":["src/demo/Choices.java"]}), Default::default()).await?;
    assert_eq!(result["results"].as_array().unwrap().len(), 3);
    for item in result["results"].as_array().unwrap() {
        assert_eq!(item["stats"]["totalBranches"], 6, "{result}");
        assert_eq!(item["stats"]["coveredBranches"], 2);
    }
    Ok(())
}

#[tokio::test]
async fn coverage_missing_switch_default_makes_the_line_partial() -> Result<()> {
    let Some((_dir, e, id)) = choices_report().await? else {
        return Ok(());
    };
    let result = e
        .call(
            "coverage_get_file",
            json!({"runId":id,"filePath":"src/demo/Choices.java"}),
            Default::default(),
        )
        .await?;
    assert_eq!(result["partial"], json!(["5"]));
    assert_eq!(result["hits"]["5"], 2);
    assert_eq!(result["none"], json!(["3", "8", "13-17"]));
    Ok(())
}

#[tokio::test]
async fn coverage_selectors_keep_unmeasured_bytecode_lines_separate_from_totals() -> Result<()> {
    if !agents_available()? || rivo_toolchain::commands::java_home().is_none() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for (file, contents) in [
        (
            "entry/Start.java",
            include_str!("../../../../tests/fixtures/jvm/coverage/entry/Start.java"),
        ),
        (
            "entry/Local.java",
            include_str!("../../../../tests/fixtures/jvm/coverage/entry/Local.java"),
        ),
        (
            "helpers/Helper.java",
            include_str!("../../../../tests/fixtures/jvm/coverage/helpers/Helper.java"),
        ),
    ] {
        let file = root.join("src").join(file);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, contents)?;
    }
    fs::write(root.join("notes.txt"), "notes")?;
    let config = Config {
        profile: Profile::Development,
        ..Default::default()
    };
    let engine = Engine::new(&[root.into()], config.clone())?;
    for (class, hits) in [
        ("entry.Start", true),
        ("unknown.Never", true),
        ("unknown.Never", false),
    ] {
        let run = engine
            .call(
                "coverage_run_configuration",
                json!({"filePath":"src/entry/Start.java","line":6,
            "classNames":[class],"collectHitCounts":hits,"timeout":30000}),
                Default::default(),
            )
            .await?;
        assert_eq!(run["coverageStatus"], "loaded", "{run}");
        let id = &run["runId"];
        let client = Engine::new(&[root.into()], config.clone())?;
        let stats = client
            .call(
                "coverage_get_stats",
                json!({"runId":id}),
                Default::default(),
            )
            .await?;
        if class == "entry.Start" {
            assert_eq!(stats["results"][0]["stats"]["totalClasses"], 1);
        } else {
            assert_eq!(
                stats["results"],
                json!([{"type":"all","error":"Coverage statistics were not produced for this run."}])
            );
        }
        for (path, expected) in [
            ("src/entry/Local.java", json!(["3", "5"])),
            ("src/helpers/Helper.java", json!(["3", "5", "8", "10"])),
            ("src/entry/Start.java", json!(["5", "7"])),
        ] {
            if class == "entry.Start" && path.ends_with("Start.java") {
                continue;
            }
            let file = client
                .call(
                    "coverage_get_file",
                    json!({"runId":id,"filePath":path}),
                    Default::default(),
                )
                .await?;
            assert_eq!(file["full"], json!([]));
            assert_eq!(file["partial"], json!([]));
            assert_eq!(
                file["none"],
                if hits { expected } else { json!([]) },
                "{file}"
            );
            assert_eq!(file.get("hits"), hits.then(|| json!({})).as_ref());
        }
        let result = client
            .call(
                "coverage_get_file",
                json!({"runId":id,"filePath":"notes.txt"}),
                Default::default(),
            )
            .await;
        assert!(
            result.is_err(),
            "Text files should not produce a successful empty coverage report"
        );
    }
    Ok(())
}
