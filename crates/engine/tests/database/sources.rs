//! A file inspection issues a project-local handle for immutable import data.
//! It is never implicitly promoted to an SQL query or reopened from a path.
mod dialect;
use super::*;
use std::fs;

async fn inspect(e: &Arc<Engine>, handle: &Value, count: usize) -> Result<Value> {
    call(
        e,
        "inspect_import_query",
        json!({"resultSetId": handle, "sampleRowLimit": count}),
    )
    .await
}

#[tokio::test]
async fn reinspection_uses_the_original_file_dialect_and_an_independent_row_window() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let path = root.path().join("table.txt");
    fs::write(&path, b"key;name;name\r\n1;caf\xe9;yes\r\n2;tea;no\r\n")?;
    let args = json!({"source":{
        "filePath":path,"firstColumnIsHeader":true,"firstRowIsHeader":true,"charset":"ISO-8859-1",
        "csvFormat":{"valueSeparator":";","recordSeparator":"\r\n","quote":"\"","quoteEscape":"\"\"",
        "nullText":"NULL","trimWhitespace":true}
    },"sampleRowLimit":1});
    let first = call(&e, "inspect_import_file", args).await?;
    assert_eq!(first["resultSet"]["sampleRows"], json!([["café", "yes"]]));
    assert_eq!(first["warnings"].as_array().unwrap().len(), 1);
    let token = &first["resultSet"]["resultSetId"];
    fs::write(path, "changed;on;disk")?;
    assert_eq!(inspect(&e, token, 1).await?, first);
    let mut expected = first.clone();
    expected["resultSet"]["sampleRows"] = json!([["café", "yes"], ["tea", "no"]]);
    assert_eq!(inspect(&e, token, 2).await?, expected);
    assert_eq!(inspect(&e, token, 1).await?, first);
    Ok(())
}

#[tokio::test]
async fn scripted_sources_keep_loader_identity_and_do_not_cross_sessions() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let path = root.path().join("sample.json");
    fs::write(&path, r#"[{"id":1},{"id":2}]"#)?;
    let first = call(
        &e,
        "inspect_import_file",
        json!({"source":{"filePath":path}}),
    )
    .await?;
    assert_eq!(first["resultSet"]["loaderId"], "JSON");
    let token = &first["resultSet"]["resultSetId"];
    assert_eq!(inspect(&e, token, 2).await?, first);
    let other = open(root.path(), false)?;
    assert!(inspect(&other, token, 2).await.is_err());
    Ok(())
}

#[tokio::test]
async fn file_handles_cannot_be_used_as_sql_pages_or_exports() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let path = root.path().join("private.csv");
    fs::write(&path, "name,price\nconfidential,1\n")?;
    let first = call(
        &e,
        "inspect_import_file",
        json!({"source":{"filePath":path}}),
    )
    .await?;
    let token = &first["resultSet"]["resultSetId"];
    let page = call(
        &e,
        "fetch_query_result",
        json!({"resultSetId":token,"offset":0}),
    )
    .await?;
    assert_eq!(page["hasNext"], false);
    assert!(page.get("text").is_none(), "{page}");
    assert!(
        page["errorMessage"].as_str().unwrap().contains("not found"),
        "{page}"
    );
    let error = call(
        &e,
        "export_query_result",
        json!({
            "resultSetId":token,"extractorName":"CSV","exportConfig":{},"fileName":"reexport"
        }),
    )
    .await
    .unwrap_err();
    assert!(!error.to_string().contains("confidential"));
    assert!(!root.path().join("reexport_preview.csv").exists());
    Ok(())
}

#[tokio::test]
async fn large_row_limits_return_available_samples_without_preallocating_the_request() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let path = root.path().join("rows.csv");
    let mut text = String::from("id,name\n");
    for n in 1..=1204 {
        text.push_str(&format!("{n},item{n}\n"));
    }
    fs::write(&path, text)?;
    let full = call(
        &e,
        "inspect_import_file",
        json!({"source":{"filePath":path},"sampleRowLimit":i32::MAX}),
    )
    .await?;
    let preview = full["filePreview"].as_str().unwrap();
    assert_eq!(preview.lines().count(), 20);
    assert!(preview.ends_with("19,item19"));
    let set = &full["resultSet"];
    assert_eq!(set["sampleRows"].as_array().unwrap().len(), 1204);
    assert_eq!(set["sampleRows"][1203], json!(["1204", "item1204"]));
    let id = &set["resultSetId"];
    for n in [0, 1, 1001, 10001] {
        let sample = inspect(&e, id, n).await?;
        assert_eq!(
            sample["resultSet"]["sampleRows"].as_array().unwrap().len(),
            n.min(1204)
        );
    }
    for (tool, args) in [
        (
            "inspect_import_file",
            json!({"source":{"filePath":path},"sampleRowLimit":-1}),
        ),
        (
            "inspect_import_query",
            json!({"resultSetId":id,"sampleRowLimit":-1}),
        ),
    ] {
        assert_eq!(
            call(&e, tool, args).await.unwrap_err().to_string(),
            "MCP tool call has been failed: Requested element count -1 is less than zero."
        );
    }
    Ok(())
}

#[tokio::test]
async fn source_errors_name_the_requested_file_and_charset_without_leaking_os_details() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let empty = root.path().join("empty.csv");
    let missing = root.path().join("missing.csv");
    let data = root.path().join("data.csv");
    fs::write(&empty, "")?;
    fs::write(&data, "id,item\n1,茶\n")?;
    for (source, expected) in [
        (
            json!({"filePath":data,"charset":"unknown-name"}),
            "Unknown charset: unknown-name".into(),
        ),
        (
            json!({"filePath":empty}),
            format!(
                "Could not read {} as a source: couldn't parse header.",
                empty.display()
            ),
        ),
        (
            json!({"filePath":missing}),
            format!("File not found: {}", missing.display()),
        ),
        (
            json!({"filePath":"data.csv"}),
            "File not found: data.csv".into(),
        ),
    ] {
        let err = call(&e, "inspect_import_file", json!({"source":source}))
            .await
            .unwrap_err();
        assert_eq!(format!("{err:#}"), expected);
    }
    Ok(())
}

#[tokio::test]
async fn missing_query_results_validate_page_size_and_return_a_structured_failure_for_offsets()
-> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let id = json!("rivo-absent");
    let err = inspect(&e, &id, 1).await.unwrap_err();
    assert_eq!(
        format!("{err:#}"),
        "Unknown source id `rivo-absent`: this project never issued it."
    );
    for args in [
        json!({"resultSetId":id,"offset":-1}),
        json!({"resultSetId":id,"offset":0,"pageSize":1000}),
    ] {
        let page = call(&e, "fetch_query_result", args).await?;
        assert_eq!(
            page,
            json!({"hasNext":false,"resultSetId":id,"errorMessage":"Attempt to fetch query result has failed: Query result set was not found"})
        );
    }
    for size in [-1, 0, 1001, 10000] {
        let err = call(
            &e,
            "fetch_query_result",
            json!({"resultSetId":id,"offset":0,"pageSize":size}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.to_string(), "pageSize must be in range 1..1000");
    }
    let err = call(
        &e,
        "export_query_result",
        json!({"resultSetId":id,"extractorName":"CSV","fileName":"missing","exportConfig":{}}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        format!("{err:#}"),
        "Query result set with id rivo-absent was not found"
    );
    Ok(())
}

#[tokio::test]
async fn strict_extractor_catalog_keeps_both_csv_descriptors_but_enhanced_names_are_unique()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    for enhanced in [false, true] {
        let engine = Engine::new(
            &[dir.path().into()],
            Config {
                enhanced,
                ..Default::default()
            },
        )?;
        let list = call(&engine, "list_data_extractors", json!({})).await?;
        let rows = list["extractors"].as_array().unwrap();
        let names = rows
            .iter()
            .map(|row| row["extractorName"].as_str().unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(names.len(), 18);
        assert_eq!(rows.len(), if enhanced { 18 } else { 19 });
        let csv = rows
            .iter()
            .filter(|v| v["extractorName"] == "CSV")
            .collect::<Vec<_>>();
        assert_eq!(
            csv[0]["applicableOptions"],
            json!(["addColumnHeader", "addRowHeader", "isTransposed"])
        );
        if !enhanced {
            assert_eq!(csv[1]["applicableOptions"], json!(["isTransposed"]));
        }
    }
    Ok(())
}

#[tokio::test]
async fn strict_reinspection_keeps_the_cached_sample_while_the_file_rows_remain_complete()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("numbers.csv");
    let mut csv = String::from("id,name\r\n");
    for i in 1..=1204 {
        csv.push_str(&format!("{i},row{i}\r\n"));
    }
    fs::write(&path, csv)?;
    let engine = open(dir.path(), false)?;
    let report = call(
        &engine,
        "inspect_import_file",
        json!({"source":{"filePath":path},"sampleRowLimit":1}),
    )
    .await?;
    assert_eq!(
        report["resultSet"]["csvFormat"],
        json!({"quoteEscape":"\"\""})
    );
    assert!(!report["filePreview"].as_str().unwrap().contains('\r'));
    let id = &report["resultSet"]["resultSetId"];
    let more = inspect(&engine, id, 5000).await?;
    assert_eq!(
        more["resultSet"]["sampleRows"].as_array().unwrap().len(),
        1000
    );
    assert_eq!(more["resultSet"]["sampleRows"][999][1], "row1000");
    assert_eq!(inspect(&engine, id, 1).await?, report);
    Ok(())
}

#[tokio::test]
async fn all_text_records_are_data_unless_a_header_is_explicit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("words.csv");
    fs::write(&path, "one,two\nred,blue\ngreen,black\n")?;
    let engine = open(dir.path(), false)?;
    let result = call(
        &engine,
        "inspect_import_file",
        json!({"source":{"filePath":path}}),
    )
    .await?;
    assert_eq!(result["firstRowIsHeader"], false);
    assert_eq!(result["resultSet"]["columns"][0]["name"], "C1");
    assert_eq!(result["resultSet"]["sampleRows"][0][0], "one");
    let explicit = call(
        &engine,
        "inspect_import_file",
        json!({"source":{"filePath":path, "firstRowIsHeader":true}}),
    )
    .await?;
    assert_eq!(explicit["resultSet"]["columns"][0]["name"], "one");
    assert_eq!(explicit["resultSet"]["sampleRows"][0][0], "red");
    Ok(())
}

#[tokio::test]
async fn automatic_column_names_still_consider_a_discarded_row_header() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let path = root.path().join("people.csv");
    fs::write(&path, "id,name\n1,Ada\n2,小明\n")?;
    let result = call(
        &e,
        "inspect_import_file",
        json!({"source":{"filePath":path,"firstColumnIsHeader":true}}),
    )
    .await?;
    assert_eq!(result["firstRowIsHeader"], true);
    assert_eq!(
        result["resultSet"]["columns"],
        json!([{"index":0,"name":"name","typeName":"text"}])
    );
    assert_eq!(
        result["resultSet"]["sampleRows"],
        json!([["Ada"], ["小明"]])
    );
    Ok(())
}

#[tokio::test]
async fn explicit_jvm_charsets_do_not_silently_treat_ascii_and_latin1_as_windows_1252() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let path = root.path().join("names.csv");
    fs::write(&path, b"id,name\n1,\x80\n")?;
    for (charset, expected) in [("ISO-8859-1", "\u{80}"), ("windows-1252", "€")] {
        let report = call(
            &e,
            "inspect_import_file",
            json!({"source":{"filePath":path,"charset":charset}}),
        )
        .await?;
        assert_eq!(
            report["resultSet"]["sampleRows"][0][1], expected,
            "{charset}"
        );
    }
    for charset in ["US-ASCII", "ascii", "UTF-8"] {
        let result = call(
            &e,
            "inspect_import_file",
            json!({"source":{"filePath":path,"charset":charset}}),
        )
        .await;
        assert!(
            result.is_err(),
            "{charset} must reject a non-representable input"
        );
    }
    Ok(())
}
