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
    let path = format!("src/tester/{file}.java");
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
        assert_eq!(actual, expected, "{file} {tool}: {response}");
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
