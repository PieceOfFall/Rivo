//! Public MCP examples collected by the pinned navigation probes. Hash
//! admission is contributor-specific, lookup still uses the requested name.
use super::*;

fn project() -> Result<Catalog> {
    let dir = tempfile::tempdir()?;
    for (name, src) in [
        (
            "Host.java",
            include_str!("../../../../../tests/fixtures/navigation/reference/hash/Host.java"),
        ),
        (
            "Runner.java",
            include_str!("../../../../../tests/fixtures/navigation/reference/link/Runner.java"),
        ),
        (
            "WidgetManager.java",
            include_str!(
                "../../../../../tests/fixtures/navigation/reference/nesting/WidgetManager.java"
            ),
        ),
    ] {
        fs::write(dir.path().join(name), src)?;
    }
    fs::write(
        dir.path().join("WeaveCandidate.java"),
        "package app.local; public class WeaveCandidate {}",
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    Ok(Catalog { _dir: dir, engine })
}

#[tokio::test]
async fn final_pass_filters_each_contributor_by_java_hash() -> Result<()> {
    let app = project()?;
    for (n, expected) in [
        (0, vec![]),
        (1, vec!["Host:10"]),
        (2, vec!["Host:17"]),
        (3, vec!["Host:20"]),
        (4, vec!["Host:26", "Host:28", "Host:29"]),
    ] {
        let term = format!("VectorPlane{n}");
        let (direct, _) = app.query(json!({"q":format!("{term}Zip")})).await?;
        assert_eq!(direct.len(), 3);
        let (mut rows, more) = app.query(json!({"q":format!("{term}*Z")})).await?;
        if rows.len() == 3 {
            assert_eq!(rows[0], "Host:26");
            rows[1..].sort();
        }
        assert_eq!(rows, expected, "{term}");
        assert!(!more);
    }
    assert_eq!(app.query(json!({"q":"VectorPlane*Zi"})).await?.0.len(), 15);
    assert_eq!(app.query(json!({"q":"VectorPlane*Z"})).await?.0.len(), 6);
    Ok(())
}

#[tokio::test]
async fn models_transform_class_markup_and_reject_explicit_constructors_and_local_owners()
-> Result<()> {
    let app = project()?;
    {
        let query = "LumenWorker";
        let mut hits = app.query(json!({"q":query})).await?.0;
        hits.sort();
        assert_eq!(hits, ["WidgetManager:13", "WidgetManager:28"], "{query}");
    }
    assert_eq!(
        app.query(json!({"q":"@WeaveCandidate"})).await?.0,
        ["WeaveCandidate:1"]
    );
    for query in ["@@WeaveCandidate", "LumenWorker.linkWorker"] {
        assert!(app.query(json!({"q":query})).await?.0.is_empty(), "{query}");
    }
    for (limit, more) in [(1, true), (2, false), (5001, false)] {
        let result = app.query(json!({"q":"link.Single","limit":limit})).await?;
        assert_eq!(result, (vec!["Runner:15".to_owned()], more));
    }
    let err = app
        .query(json!({"q":"Single", "paths":["! "]}))
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "Exclude pattern is empty");
    Ok(())
}

#[tokio::test]
async fn member_container_uses_anonymous_null_and_local_simple_names() -> Result<()> {
    let app = project()?;
    let (mut rows, _) = app.query(json!({"q":"linkWorker"})).await?;
    assert_eq!(rows.len(), 5);
    // Equal full names do not have an intrinsic source-line order.
    rows[1..3].sort();
    assert_eq!(
        rows,
        [
            "WidgetManager:21",
            "WidgetManager:17",
            "WidgetManager:29",
            "WidgetManager:46",
            "WidgetManager:36"
        ]
    );
    Ok(())
}
