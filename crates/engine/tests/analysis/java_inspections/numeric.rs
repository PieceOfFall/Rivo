//! Inspect numeric expressions through the public tool, including both
//! overlapping diagnostics at the start of the recorded mask.
use super::{Config, Engine, Result, at, findings, fs, json, workspace};

const HEX: &str = "NegativeIntConstantInLongContext";
const BITS: &str = "PointlessBitwiseExpression";

macro_rules! source {
    ($file:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/inspections/numeric/",
            $file
        ))
    };
}

#[tokio::test]
async fn recorded_mask_and_widened_literal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("src/check"))?;
    fs::create_dir(root.join(".idea"))?;
    fs::write(
        root.join(".idea/misc.xml"),
        r#"<project><component name="ProjectRootManager" languageLevel="JDK_17" project-jdk-name="temurin21" project-jdk-type="JavaSDK"/></project>"#,
    )?;
    fs::write(
        root.join(".idea/modules.xml"),
        r#"<project><component name="ProjectModuleManager"><modules><module filepath="$PROJECT_DIR$/sample.iml"/></modules></component></project>"#,
    )?;
    fs::write(
        root.join("sample.iml"),
        r#"<module type="JAVA_MODULE" version="4">
        <component name="NewModuleRootManager" LANGUAGE_LEVEL="JDK_17">
            <content url="file://$MODULE_DIR$">
                <sourceFolder url="file://$MODULE_DIR$/src" isTestSource="false"/>
            </content>
            <orderEntry type="inheritedJdk"/>
            <orderEntry type="sourceFolder" forTests="false"/>
        </component></module>"#,
    )?;
    fs::write(root.join("src/check/Mask.java"), source!("Mask.java"))?;
    fs::write(root.join("src/check/Bits.java"), source!("Bits.java"))?;
    let engine = Engine::new(&[root.to_owned()], Config::default())?;
    for (name, count) in [("Mask", 2), ("Bits", 0)] {
        let result = engine
            .call(
                "lint_files",
                json!({"files":[format!("src/check/{name}.java")],
                       "min_severity":"warning","timeout":90000}),
                Default::default(),
            )
            .await?;
        assert!(result.get("more").is_none(), "{result}");
        // Strict lint_files drops clean items. A timed out or unanalyzed
        // item is never evidence that no problems were found.
        let items = result["items"].as_array().unwrap();
        assert!(items.len() <= 1);
        let actual: Vec<_> = items
            .iter()
            .flat_map(|item| {
                assert!(item["notAnalyzedReason"].is_null(), "{item}");
                assert_ne!(item["timedOut"], true, "{item}");
                item["problems"].as_array().unwrap()
            })
            .filter(|p| p["inspectionId"] == BITS || p["inspectionId"] == HEX)
            .map(|p| {
                assert_eq!(p["line"], 3);
                assert_eq!(p["column"], 51);
                assert_eq!(p["severity"], "WARNING");
                (
                    p["inspectionId"].as_str().unwrap(),
                    p["description"].as_str().unwrap(),
                )
            })
            .collect();
        let expected = [
            (HEX, "Negative int hexadecimal constant in long context"),
            (
                BITS,
                "'0xffffffff & src >> shift' can be replaced with 'src >> shift'",
            ),
        ];
        assert_eq!(actual.as_slice(), &expected[..count], "{result}");

        let single = engine
            .call(
                "get_file_problems",
                json!({"filePath":format!("src/check/{name}.java"),
                       "errorsOnly":false,"timeout":90000}),
                Default::default(),
            )
            .await?;
        assert_ne!(single["timedOut"], true, "{single}");
        let errors = single["errors"].as_array().unwrap();
        assert!(!errors.iter().any(|p| p["severity"] == "ERROR"), "{single}");
        let at_mask: Vec<_> = errors
            .iter()
            .filter(|p| p["line"] == 3 && p["column"] == 51)
            .map(|p| p["description"].as_str().unwrap())
            .collect();
        let messages: Vec<_> = expected[..count].iter().map(|(_, msg)| *msg).collect();
        assert_eq!(at_mask, messages, "{single}");
    }
    Ok(())
}

#[tokio::test]
async fn expected_type_is_local_to_the_expression() -> Result<()> {
    let (_dir, engine) = workspace(&[("Expected.java", source!("Expected.java"))])?;
    let rows = findings(&engine, "Expected", "warning").await?;
    assert_eq!(
        at(&rows, HEX),
        [
            (7, 25),
            (8, 28),
            (9, 27),
            (19, 23),
            (20, 23),
            (23, 18),
            (24, 18),
            (25, 30),
            (26, 30),
            (28, 17),
            (31, 25),
            (32, 34),
            (34, 34),
            (35, 36),
            (37, 38),
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn selected_parameter_and_other_assertion_operand_matter() -> Result<()> {
    let (_dir, engine) = workspace(&[("Calls.java", source!("Calls.java"))])?;
    let rows = findings(&engine, "Calls", "warning").await?;
    assert_eq!(at(&rows, HEX), [(9, 14), (12, 23), (13, 17), (14, 20)]);
    Ok(())
}

#[tokio::test]
async fn final_initializers_retain_literal_origin_across_edits() -> Result<()> {
    let input = source!("Masks.java");
    let (dir, engine) = workspace(&[("Use.java", source!("Use.java")), ("Masks.java", input)])?;
    let path = dir.path().join("src/tester/Masks.java");
    let check = async || -> Result<Vec<(u64, u64)>> {
        // Select both revisions. A watcher event may not yet have reached
        // the index on the first query immediately after writing the file.
        let response = engine
            .call(
                "lint_files",
                json!({"files":["src/tester/Use.java","src/tester/Masks.java"],
                       "min_severity":"warning"}),
                Default::default(),
            )
            .await?;
        assert!(response.get("more").is_none(), "{response}");
        let mut positions = Vec::new();
        for item in response["items"].as_array().unwrap() {
            assert!(item["notAnalyzedReason"].is_null(), "{item}");
            assert_ne!(item["timedOut"], true, "{item}");
            let rows = item["problems"].as_array().unwrap();
            assert!(!rows.iter().any(|p| p["severity"] == "ERROR"), "{rows:?}");
            if item["filePath"] == "src/tester/Use.java" {
                positions.extend(at(rows, HEX));
            }
        }
        Ok(positions)
    };
    assert_eq!(check().await?, [(3, 38)]);
    fs::write(&path, input.replace("0xffffffff", "-1"))?;
    assert!(check().await?.is_empty());
    fs::write(&path, input)?;
    assert_eq!(check().await?, [(3, 38)]);
    Ok(())
}

#[tokio::test]
async fn unrelated_final_fields_preserve_binding_and_multiplicity() -> Result<()> {
    for extra in [0, 256] {
        let mut members = String::from("package tester; interface Extra {\n");
        for i in 0..extra {
            members.push_str(&format!("int MASK{i} = 0xffffffff, ALIAS{i} = MASK{i};\n"));
        }
        members.push_str("}\n");
        let (_dir, engine) = workspace(&[
            ("Bindings.java", source!("Bindings.java")),
            ("Masks.java", source!("Masks.java")),
            ("Extra.java", &members),
        ])?;
        let rows = findings(&engine, "Bindings", "warning").await?;
        assert!(!rows.iter().any(|p| p["severity"] == "ERROR"), "{rows:?}");
        assert_eq!(
            at(&rows, HEX),
            [(3, 34), (7, 16), (15, 16), (17, 48)],
            "{extra} extra fields: {rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn literal_identity_complement_and_side_effect_rules() -> Result<()> {
    let (_dir, engine) = workspace(&[("Bitwise.java", source!("Bitwise.java"))])?;
    let rows = findings(&engine, "Bitwise", "warning").await?;
    assert_eq!(
        at(&rows, BITS),
        [
            (4, 30),
            (5, 32),
            (6, 31),
            (7, 32),
            (8, 38),
            (9, 30),
            (10, 35),
            (12, 33),
            (13, 35),
            (18, 31),
            (20, 34),
            (21, 29),
            (21, 30),
            (23, 41),
            (24, 41),
            (25, 39),
            (26, 42),
            (27, 45),
            (28, 39),
        ],
        "{rows:?}"
    );
    for (line, description) in [
        (5, "'x & 0' can be replaced with '0L'"),
        (7, "'x ^ -1' can be replaced with '~x'"),
        (10, "'x | ~x' can be replaced with '-1L'"),
        (12, "'~~x' can be replaced with 'x'"),
        (13, "'~(x - 1)' can be replaced with '-x'"),
        (23, "'x|0|y|0' can be replaced with 'x|y|0'"),
        (24, "'x | 0' can be replaced with 'x'"),
        (25, "'x << 0' can be replaced with 'x'"),
        (26, "'y & -1' can be replaced with 'y'"),
        (27, "'0 | y' can be replaced with 'y'"),
        (28, "'x<<0<<1' can be replaced with 'x<<1'"),
    ] {
        assert!(
            rows.iter().any(|p| p["inspectionId"] == BITS
                && p["line"] == line
                && p["description"] == description),
            "{rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn source_suppressions_and_profile_levels_remain_independent() -> Result<()> {
    let (dir, engine) = workspace(&[("Controls.java", source!("Controls.java"))])?;
    let rows = findings(&engine, "Controls", "warning").await?;
    assert_eq!(at(&rows, HEX), [(4, 31), (7, 32)]);
    assert_eq!(at(&rows, BITS), [(6, 31), (7, 32)]);
    let profiles = dir.path().join(".idea/inspectionProfiles");
    fs::create_dir_all(&profiles)?;
    fs::write(
        profiles.join("Project_Default.xml"),
        format!(
            r#"<component name="InspectionProjectProfileManager"><profile version="1.0">
            <option name="myName" value="Project Default"/>
            <inspection_tool class="{BITS}" enabled="false" level="WARNING" enabled_by_default="false"/>
            <inspection_tool class="{HEX}" enabled="true" level="ERROR" enabled_by_default="true"/>
            </profile></component>"#
        ),
    )?;
    let promoted = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let rows = findings(&promoted, "Controls", "warning").await?;
    assert_eq!(at(&rows, HEX), [(4, 31), (7, 32)]);
    assert!(at(&rows, BITS).is_empty());
    assert!(
        rows.iter()
            .all(|p| p["inspectionId"] != HEX || p["severity"] == "ERROR")
    );
    Ok(())
}

#[tokio::test]
async fn bitwise_equivalence_needs_binding_and_side_effect_evidence() -> Result<()> {
    let (_dir, engine) = workspace(&[("Equivalence.java", source!("Equivalence.java"))])?;
    let rows = findings(&engine, "Equivalence", "warning").await?;
    assert_eq!(
        at(&rows, BITS),
        [
            (6, 27),
            (8, 42),
            (9, 40),
            (10, 27),
            (12, 47),
            (15, 26),
            (16, 34),
            (17, 44),
            (20, 50),
            (23, 49),
            (25, 33),
            (26, 27),
        ],
        "{rows:?}"
    );
    Ok(())
}

#[tokio::test]
async fn optional_constant_evaluation_excludes_mutable_variables() -> Result<()> {
    let (dir, engine) = workspace(&[("Options.java", source!("Options.java"))])?;
    let rows = findings(&engine, "Options", "warning").await?;
    assert_eq!(at(&rows, BITS), [(9, 33)]);
    let profiles = dir.path().join(".idea/inspectionProfiles");
    fs::create_dir_all(&profiles)?;
    fs::write(
        profiles.join("Project_Default.xml"),
        format!(
            r#"<component name="InspectionProjectProfileManager"><profile version="1.0">
            <option name="myName" value="Project Default"/>
            <inspection_tool class="{BITS}" enabled="true" level="WARNING" enabled_by_default="true">
                <option name="m_ignoreExpressionsContainingConstants" value="false"/>
            </inspection_tool>
            </profile></component>"#
        ),
    )?;
    let configured = Engine::new(&[dir.path().to_owned()], Config::default())?;
    let rows = findings(&configured, "Options", "warning").await?;
    assert_eq!(at(&rows, BITS), [(5, 30), (6, 32), (8, 32), (9, 33)]);
    Ok(())
}

#[tokio::test]
async fn replacements_keep_sibling_comments_and_use_the_promoted_width() -> Result<()> {
    let (_dir, engine) = workspace(&[("Edges.java", source!("Edges.java"))])?;
    let rows = findings(&engine, "Edges", "warning").await?;
    let expected = [
        (3, 40, "0L"),
        (4, 27, "0"),
        (5, 26, "0L"),
        (6, 31, "x /*tail*/"),
        (7, 32, "/*head*/ x"),
        (8, 37, "x"),
        (10, 30, "~((byte)x)"),
        (11, 29, "-x"),
        (12, 30, "~x"),
        (14, 31, "x"),
        (15, 36, "~x"),
        (16, 35, "x"),
    ];
    assert_eq!(at(&rows, BITS), expected.map(|(line, col, _)| (line, col)));
    assert!(at(&rows, HEX).is_empty());
    for (line, _, replacement) in expected {
        let original = source!("Edges.java")
            .lines()
            .nth(line as usize - 1)
            .unwrap()
            .split_once("return ")
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        let description = format!("'{original}' can be replaced with '{replacement}'");
        assert!(
            rows.iter().any(|p| p["inspectionId"] == BITS
                && p["line"] == line
                && p["description"] == description),
            "{description}: {rows:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn block_lambda_return_does_not_prune_nested_inspections() -> Result<()> {
    let (_dir, engine) = workspace(&[("LambdaFrames.java", source!("LambdaFrames.java"))])?;
    let rows = findings(&engine, "LambdaFrames", "warning").await?;
    assert_eq!(at(&rows, HEX), [(6, 39), (7, 43), (15, 16)], "{rows:?}");
    assert_eq!(at(&rows, BITS), [(9, 47)], "{rows:?}");
    assert!(!rows.iter().any(|p| p["severity"] == "ERROR"), "{rows:?}");
    Ok(())
}
