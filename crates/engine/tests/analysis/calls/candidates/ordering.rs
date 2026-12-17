//! Keep the full signatures and their order. These are presentation tests,
//! independent of invocation binding and source rename selection.
use super::{Config, Engine, Result, alternatives, fs};

#[tokio::test]
async fn qualified_fragments_order_word_starts_acronyms_and_inner_substrings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Dictionary.java"),
        r#"package initials;
class Dictionary {
    void insertIONClient() {}
    void validateIORClass() {}
    void newIOClientLine() {}
    void getGUIDName() {}
    void getUIDName() {}
    void getIDName() {}
    void getXLabelItem() {}
    void reLABELItem() {}
    void recordOrderClass() {}
    void orderClient() {}
}
"#,
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    for (term, expected) in [
        (
            "IOC",
            &["newIOClientLine", "insertIONClient", "validateIORClass"][..],
        ),
        ("IdN", &["getIDName", "getGUIDName", "getUIDName"]),
        ("uidN", &["getUIDName", "getGUIDName"]),
        ("LabI", &["reLABELItem", "getXLabelItem"]),
        (
            "rC",
            &["recordOrderClass", "orderClient", "validateIORClass"],
        ),
    ] {
        let query = format!("initials.Dictionary.{term}");
        let actual = alternatives(&engine, &query).await?;
        let ordered = expected
            .iter()
            .map(|n| format!("initials.Dictionary.{n}()"))
            .collect::<Vec<_>>();
        assert_eq!(actual, ordered, "{term}");
    }
    Ok(())
}

#[tokio::test]
async fn folded_ties_share_a_file_index_but_preserve_explicit_capitals() -> Result<()> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Gateway.java"),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/navigation/ordering/Gateway.java"
        )),
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    for (term, expected) in [
        (
            "http",
            &[
                "http2Client",
                "http_client",
                "httpClient",
                "newHttpClient",
                "newHTTPClient",
                "openHttpConnection",
                "startHTTPClient",
            ][..],
        ),
        (
            "routeB",
            &[
                "routeById",
                "routeByID",
                "routeByIndex",
                "routeByItem",
                "route_body_id",
                "rerouteById",
            ],
        ),
        (
            "HTC",
            &[
                "httpClient",
                "http2Client",
                "http_client",
                "newHTTPClient",
                "startHTTPClient",
                "newHttpClient",
                "openHttpConnection",
            ],
        ),
    ] {
        let actual = alternatives(&engine, &format!("sample.Gateway.{term}")).await?;
        let expected = expected
            .iter()
            .map(|n| format!("sample.Gateway.{n}()"))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "{term}");
    }
    Ok(())
}

fn numbered() -> Result<(tempfile::TempDir, super::Arc<Engine>)> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("Routes.java"),
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/navigation/ordering/Routes.java"
        )),
    )?;
    let engine = Engine::new(&[dir.path().into()], Config::default())?;
    Ok((dir, engine))
}

#[tokio::test]
async fn repeated_owner_initials_require_distinct_characters() -> Result<()> {
    let (_dir, engine) = numbered()?;
    for (term, expected) in [
        ("Target11", &["11", "112"][..]),
        (
            "Target2",
            &["02", "112", "12", "121", "2", "20", "23", "X2"],
        ),
        ("Target0", &["02", "10", "101", "20"]),
        ("TargetBB", &["BB", "BlueBox"]),
    ] {
        let query = format!("versions.{term}.hand");
        let actual = alternatives(&engine, &query).await?;
        let expected = expected
            .iter()
            .map(|n| format!("versions.Target{n}.handle{n}()"))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "{term}");
    }
    Ok(())
}

#[tokio::test]
async fn digits_in_method_names_consume_a_run_and_rank_shorter_gaps_first() -> Result<()> {
    let (_dir, engine) = numbered()?;
    for (term, expected) in [
        (
            "fetch2",
            &["20", "23", "2", "02", "121", "12", "X2", "112"][..],
        ),
        ("fetch1E", &["1", "10", "11", "12", "101", "112", "121"]),
        ("fetch12E", &["12", "121"]),
    ] {
        let query = format!("versions.Directory.{term}");
        let actual = alternatives(&engine, &query).await?;
        let expected = expected
            .iter()
            .map(|n| format!("versions.Directory.fetch{n}Entry()"))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "{term}");
    }
    Ok(())
}
