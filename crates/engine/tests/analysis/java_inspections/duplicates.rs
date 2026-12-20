//! IDEA IU-263.8311.190, default Java duplicate inspection.
use super::{Engine, Result, Value, fs, json, workspace};
use std::sync::Arc;

const ID: &str = "DuplicatedCode";
macro_rules! source {
    ($file:literal) => {
        (
            concat!($file, ".java"),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/fixtures/inspections/duplicates/",
                $file,
                ".java"
            )),
        )
    };
}

async fn check(engine: &Arc<Engine>, file: &str, expected: &[(u64, u64, u64)]) -> Result<()> {
    check_path(engine, &format!("src/tester/{file}.java"), expected).await
}

async fn check_path(engine: &Arc<Engine>, path: &str, expected: &[(u64, u64, u64)]) -> Result<()> {
    for (tool, args) in [
        (
            "get_file_problems",
            json!({"filePath":path,"errorsOnly":false,"timeout":90000}),
        ),
        (
            "lint_files",
            json!({"files":[path],"min_severity":"warning","timeout":90000}),
        ),
    ] {
        let response = engine.call(tool, args, Default::default()).await?;
        let items = if tool == "lint_files" {
            assert!(response.get("more").is_none(), "{response}");
            let item = &response["items"][0];
            assert!(
                item["notAnalyzedReason"].is_null() && item["timedOut"] != true,
                "{response}"
            );
            item["problems"].as_array().map_or(&[][..], Vec::as_slice)
        } else {
            assert_ne!(response["timedOut"], true, "{response}");
            response["errors"].as_array().unwrap()
        };
        assert!(
            !items.iter().any(|p| p["severity"] == "ERROR"),
            "{response}"
        );
        let mut actual: Vec<Value> = items
            .iter()
            .filter(|p| {
                if tool == "lint_files" {
                    p["inspectionId"] == ID
                } else {
                    p["description"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("Duplicated code fragment"))
                }
            })
            .map(|p| json!([p["line"], p["column"], p["severity"], p["description"]]))
            .collect();
        actual.sort_by_key(|row| (row[0].as_u64(), row[1].as_u64()));
        let expected: Vec<_> = expected
            .iter()
            .map(|(line, col, n)| {
                json!([
                    line,
                    col,
                    "WEAK WARNING",
                    format!("Duplicated code fragment ({n} lines long)")
                ])
            })
            .collect();
        assert_eq!(actual, expected, "{path} {tool}: {response}");
    }
    Ok(())
}

#[tokio::test]
async fn weighted_ranges_ignore_local_names_but_preserve_call_names_and_literals() -> Result<()> {
    let (_dir, e) = workspace(&[
        source!("Local"),
        source!("Call"),
        source!("Literal"),
        source!("Count5"),
        source!("Count6"),
        source!("Addition7"),
        source!("Addition8"),
        source!("Cut"),
        source!("Wrapper"),
        source!("Ignore"),
        source!("Comments"),
    ])?;
    check(&e, "Local", &[(4, 9, 10), (16, 9, 10)]).await?;
    for name in ["Call", "Literal", "Count5", "Addition7", "Ignore"] {
        check(&e, name, &[]).await?;
    }
    check(&e, "Count6", &[(4, 9, 6), (13, 9, 6)]).await?;
    check(&e, "Addition8", &[(4, 9, 8), (15, 9, 8)]).await?;
    check(
        &e,
        "Cut",
        &[(4, 9, 9), (14, 9, 10), (26, 9, 9), (36, 9, 10)],
    )
    .await?;
    check(&e, "Wrapper", &[(5, 13, 9), (18, 9, 9)]).await?;
    check(&e, "Comments", &[(4, 9, 10), (16, 9, 11)]).await
}

#[tokio::test]
async fn repeated_method_in_another_file_tracks_the_snapshot() -> Result<()> {
    let pair = source!("AcrossTwo");
    let (root, e) = workspace(&[source!("AcrossOne"), pair])?;
    check(&e, "AcrossOne", &[(4, 9, 10)]).await?;
    check(&e, "AcrossTwo", &[(4, 9, 10)]).await?;
    let peer = root.path().join("src/tester").join(pair.0);
    fs::write(&peer, pair.1.replace("Math.max", "Math.min"))?;
    check(&e, "AcrossTwo", &[]).await?;
    check(&e, "AcrossOne", &[]).await?;
    fs::write(&peer, pair.1)?;
    check(&e, "AcrossTwo", &[(4, 9, 10)]).await?;
    check(&e, "AcrossOne", &[(4, 9, 10)]).await
}

#[tokio::test]
async fn operators_receivers_and_suppression_keep_java_semantics() -> Result<()> {
    let (_dir, e) = workspace(&[
        source!("Order"),
        source!("Gt"),
        source!("Subtract"),
        source!("Target"),
        source!("Unqual"),
        source!("Poly"),
        source!("Suppress"),
        source!("Exact"),
        source!("Flat"),
    ])?;
    for name in ["Order", "Gt"] {
        check(&e, name, &[(4, 9, 10), (16, 9, 10)]).await?;
    }
    for name in ["Subtract", "Target"] {
        check(&e, name, &[]).await?;
    }
    check(&e, "Unqual", &[(5, 9, 10), (17, 9, 10)]).await?;
    check(&e, "Poly", &[(5, 13, 14), (22, 13, 14)]).await?;
    check(&e, "Suppress", &[(17, 9, 10)]).await?;
    check(&e, "Exact", &[(4, 9, 8), (14, 9, 8)]).await?;
    check(&e, "Flat", &[(4, 9, 1), (7, 9, 1)]).await
}

#[tokio::test]
async fn jps_dependencies_test_roots_and_profile_thresholds() -> Result<()> {
    let (root, engine) = workspace(&[])?;
    let dir = root.path();
    let mut modules = String::new();
    for (name, dependency) in [
        ("common", None),
        ("mid", Some("common")),
        ("app", Some("mid")),
        ("other", None),
    ] {
        fs::create_dir_all(dir.join(name))?;
        modules.push_str(&format!(
            r#"<module filepath="$PROJECT_DIR$/{name}/{name}.iml"/>"#
        ));
        let edge = dependency
            .map(|d| format!(r#"<orderEntry type="module" module-name="{d}"/>"#))
            .unwrap_or_default();
        fs::write(
            dir.join(format!("{name}/{name}.iml")),
            format!(
                r#"<module type="JAVA_MODULE" version="4">
            <component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17">
            <content url="file://$MODULE_DIR$">
              <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false" />
              <sourceFolder url="file://$MODULE_DIR$/tests" isTestSource="true" />
            </content><orderEntry type="sourceFolder" forTests="false"/>{edge}</component></module>"#
            ),
        )?;
    }
    fs::write(
        dir.join(".idea/modules.xml"),
        format!(
            r#"<project><component name="ProjectModuleManager"><modules>{modules}</modules></component></project>"#
        ),
    )?;
    let mut cases = Vec::new();
    for (i, (name, peers)) in [
        ("Direct", &["common/src", "mid/src"][..]),
        ("Transitive", &["common/src", "app/src"]),
        ("Unrelated", &["other/src", "app/src"]),
        ("Same", &["common/src", "common/src"]),
        ("Tests", &["common/src", "common/tests"]),
        ("Generated", &["common/src", "common/src/generated"]),
        ("Three", &["common/src", "common/src", "common/src"]),
        ("Small", &["common/src", "common/src"]),
    ]
    .iter()
    .enumerate()
    {
        for (j, folder) in peers.iter().enumerate() {
            let module = folder.split('/').next().unwrap();
            let path = format!("{folder}/{module}");
            fs::create_dir_all(dir.join(&path))?;
            let class = format!("{name}{}", j + 1);
            let path = format!("{path}/{class}.java");
            let package = if *name == "Generated" && j == 1 {
                "generated.common"
            } else {
                module
            };
            let count = if *name == "Small" { 3 } else { 8 };
            let statements = (0..count)
                .map(|n| format!("        x = Math.max(x,{});\n", (i + 1) * 100 + n))
                .collect::<String>();
            fs::write(
                dir.join(&path),
                format!(
                    "package {package};\npublic class {class} {{\n    public int go(int x) {{\n{statements}        return x;\n    }}\n}}\n"
                ),
            )?;
            cases.push((*name, path, count + 1));
        }
    }
    let profiles = dir.join(".idea/inspectionProfiles");
    fs::create_dir(&profiles)?;
    for (options, accepted) in [
        ("", &["Direct", "Same", "Three"][..]),
        (
            r#"<GlobalSettings restrictedDuplicateScope="EVERYWHERE"/><Languages><language name="Java" minSize="20"/></Languages>"#,
            &[
                "Direct",
                "Transitive",
                "Unrelated",
                "Same",
                "Three",
                "Small",
            ],
        ),
        (
            r#"<Languages><language name="Java" minimumOccurrences="3"/></Languages>"#,
            &["Three"],
        ),
    ] {
        if !options.is_empty() {
            fs::write(
                profiles.join("Project_Default.xml"),
                format!(
                    r#"<component name="InspectionProjectProfileManager"><profile version="1.0">
              <option name="myName" value="Project Default"/>
              <inspection_tool class="DuplicatedCode" enabled="true" level="WEAK WARNING" enabled_by_default="true">{options}</inspection_tool>
            </profile></component>"#
                ),
            )?;
        }
        for (name, path, lines) in &cases {
            let expected = [(4, 9, *lines as u64)];
            check_path(
                &engine,
                path,
                if accepted.contains(name) {
                    &expected
                } else {
                    &[]
                },
            )
            .await?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn switch_labels_are_statement_siblings_but_arrow_rules_keep_their_body() -> Result<()> {
    let (root, e) = workspace(&[
        source!("Label2"),
        source!("Label3"),
        source!("Arrow4"),
        source!("Arrow5"),
        source!("Run2"),
        source!("Run3"),
        source!("Sibling1"),
        source!("Sibling2"),
    ])?;
    fs::write(
        root.path().join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17" project-jdk-name="temurin21" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    for name in ["Label2", "Arrow4", "Run2", "Sibling1"] {
        check(&e, name, &[]).await?;
    }
    check(&e, "Label3", &[(4, 9, 6), (12, 9, 6)]).await?;
    check(&e, "Arrow5", &[(4, 9, 8), (14, 9, 8)]).await?;
    check(&e, "Run3", &[(4, 9, 9), (15, 9, 9)]).await?;
    check(&e, "Sibling2", &[(4, 9, 7), (13, 9, 7)]).await
}
