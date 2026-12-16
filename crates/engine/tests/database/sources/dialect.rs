//! Exercise both the preview window and its project-local result handle.
use super::*;

fn format(value: &str, record: &str) -> Value {
    json!({"valueSeparator":value,"recordSeparator":record,"quote":"\"","quoteEscape":"\"\"",
           "nullText":"NULL","trimWhitespace":true})
}

#[tokio::test]
async fn no_column_separator_preserves_a_single_text_field_and_the_empty_label_view() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let path = root.path().join("towns.txt");
    fs::write(&path, "title\n\"East, Ontario\"\n\"Montréal \"\"QC\"\"\"\n")?;
    let e = open(root.path(), false)?;
    let mut source = json!({"filePath":path,"csvFormat":format("", "\n")});
    for (row_header, strip_label, expected) in [
        (true, false, json!([["East, Ontario"], ["Montréal \"QC\""]])),
        (
            false,
            false,
            json!([["title"], ["East, Ontario"], ["Montréal \"QC\""]]),
        ),
        (true, true, json!([[], []])),
    ] {
        source["firstRowIsHeader"] = json!(row_header);
        source["firstColumnIsHeader"] = json!(strip_label);
        let report = call(&e, "inspect_import_file", json!({"source":source})).await?;
        let set = &report["resultSet"];
        assert_eq!(set["sampleRows"], expected, "{report}");
        assert_eq!(set["csvFormat"]["valueSeparator"], "");
        assert_eq!(
            set["columns"].as_array().unwrap().len(),
            usize::from(!strip_label)
        );
        assert_eq!(inspect(&e, &set["resultSetId"], 10).await?, report);
    }
    Ok(())
}

#[tokio::test]
async fn missing_record_delimiter_never_creates_rows_the_user_did_not_specify() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("cities.txt");
    let e = open(root.path(), false)?;
    fs::write(&path, b"id;name\n1;Montr\xe9al\n")?;
    let mut source =
        json!({"filePath":path,"charset":"ISO-8859-1","csvFormat":format(";", "\r\n")});
    let result = call(&e, "inspect_import_file", json!({"source":source})).await?;
    assert_eq!(result["filePreview"], "id;name\n1;Montréal\n");
    assert_eq!(result["resultSet"]["columns"], json!([]));
    assert_eq!(result["resultSet"]["sampleRows"], json!([]));
    source["firstRowIsHeader"] = json!(false);
    let raw = call(&e, "inspect_import_file", json!({"source":source})).await?;
    assert_eq!(
        raw["resultSet"]["sampleRows"],
        json!([["id", "name\n1", "Montréal"]])
    );
    fs::write(&path, b"id;name\r\n1;Montr\xe9al\r\n")?;
    source["firstRowIsHeader"] = json!(true);
    let actual = call(&e, "inspect_import_file", json!({"source":source})).await?;
    assert_eq!(
        actual["resultSet"]["sampleRows"],
        json!([["1", "Montréal"]])
    );
    assert_eq!(
        inspect(&e, &result["resultSet"]["resultSetId"], 10).await?,
        result
    );
    Ok(())
}

#[tokio::test]
async fn explicit_dialect_previews_use_the_first_record_width_and_preserve_enhanced_rows()
-> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("cities.txt");
    fs::write(&path, "id;city\n1;London;UK\n2;Oslo\n3\n")?;
    let source = json!({"filePath":path,"csvFormat":format(";", "\n")});
    let strict = open(root.path(), false)?;
    let report = call(&strict, "inspect_import_file", json!({"source":source})).await?;
    assert_eq!(
        report["resultSet"]["sampleRows"],
        json!([["2", "Oslo"]]),
        "{report}"
    );
    assert_eq!(
        inspect(&strict, &report["resultSet"]["resultSetId"], 10).await?,
        report
    );
    let enhanced = Engine::new(
        &[root.path().into()],
        Config {
            enhanced: true,
            profile: Profile::Development,
            ..Default::default()
        },
    )?;
    let all = call(&enhanced, "inspect_import_file", json!({"source":source})).await?;
    assert_eq!(
        all["resultSet"]["sampleRows"],
        json!([["1", "London", "UK"], ["2", "Oslo", ""], ["3", "", ""]]),
        "{all}"
    );
    assert!(!all["warnings"].as_array().unwrap().is_empty());
    Ok(())
}

#[tokio::test]
async fn explicit_empty_quote_escape_disables_quotation_without_an_empty_pattern_loop() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let path = root.path().join("quotes.csv");
    fs::write(
        &path,
        "id;city\n1;\"London;UK\"\n2;\"Saint \"\"Paul\"\"\"\n",
    )?;
    let e = open(root.path(), false)?;
    for quote in ["", "\"", "'"] {
        let mut dialect = format(";", "\n");
        dialect["quote"] = json!(quote);
        dialect["quoteEscape"] = json!("");
        let report = call(
            &e,
            "inspect_import_file",
            json!({"source":{"filePath":path,"csvFormat":dialect}}),
        )
        .await?;
        assert_eq!(
            report["resultSet"]["sampleRows"],
            json!([["2", "\"Saint \"\"Paul\"\"\""]]),
            "{report}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn only_headers_have_no_inferred_columns_in_the_strict_preview() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("headers.csv");
    fs::write(&path, "id,name\n")?;
    let e = open(root.path(), false)?;
    let report = call(
        &e,
        "inspect_import_file",
        json!({"source":{"filePath":path,"firstRowIsHeader":true}}),
    )
    .await?;
    assert_eq!(report["resultSet"]["columns"], json!([]));
    assert_eq!(report["resultSet"]["sampleRows"], json!([]));
    assert_eq!(report["filePreview"], "id,name\n");
    Ok(())
}

#[tokio::test]
async fn a_nonmatching_line_separator_does_not_leave_the_parser_in_a_quoted_record() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("quoted.txt");
    let e = open(root.path(), false)?;
    let source = json!({"filePath":path,"csvFormat":format(";", "\r\n")});
    fs::write(&path, "id;city\n1;\"London;UK\"\n2;\"St \"\"Paul\"\"\"\n")?;
    let report = call(&e, "inspect_import_file", json!({"source":source})).await?;
    assert_eq!(report["resultSet"]["columns"], json!([]));
    fs::write(&path, "id;city\r1;London\r2;Oslo\r")?;
    let report = call(
        &e,
        "inspect_import_file",
        json!({"source":{
        "filePath":path,"csvFormat":source["csvFormat"],"firstRowIsHeader":false}}),
    )
    .await?;
    assert_eq!(
        report["resultSet"]["sampleRows"],
        json!([["id", "city\n1", "London\n2", "Oslo"]])
    );
    Ok(())
}

#[tokio::test]
async fn an_explicit_quote_matches_at_the_start_of_a_field_and_requires_a_valid_end() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let path = root.path().join("quoted.csv");
    let e = open(root.path(), false)?;
    let mut dialect = format(";", "\n");
    dialect["quoteEscape"] = json!("\\");
    fs::write(
        &path,
        "id;city\n1;\"London;UK\"\n2;\"St \"\"Paul\"\"\"\n3; \"Oslo\" \n",
    )?;
    let report = call(
        &e,
        "inspect_import_file",
        json!({"source":{"filePath":path,"csvFormat":dialect}}),
    )
    .await?;
    assert_eq!(
        report["resultSet"]["sampleRows"],
        json!([
            ["1", "London;UK"],
            ["2", "\"St \"\"Paul\"\"\""],
            ["3", "\"Oslo\""]
        ]),
        "{report}"
    );
    Ok(())
}
