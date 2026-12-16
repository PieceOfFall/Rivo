use super::*;
use std::{fs, path::Path};

#[tokio::test]
async fn inspect_csv_repairs_duplicate_headers_and_validates_the_sample() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let csv = root.path().join("testdata.csv");
    let raw = "id,Name,Name,,ok,price,date\n1,\"Ada, Z\",\"M\",\"\",true,31.2,2022-01-12\n2,Bob,C,D,false,,2022-05-01\n";
    fs::write(&csv, raw)?;
    let out = call(
        &e,
        "inspect_import_file",
        json!({"source":{"filePath":csv},"sampleRowLimit":1}),
    )
    .await?;
    assert_eq!(out["sourceName"], "testdata.csv");
    assert_eq!(out["firstRowIsHeader"], true);
    assert_eq!(out["firstColumnIsHeader"], false);
    assert_eq!(out["filePreview"], raw);
    assert_eq!(
        out["warnings"],
        json!([
            "column 3 header `Name` duplicates an earlier column, renamed to `Name_1`",
            "column 4 had a blank header, renamed to `C4`"
        ])
    );
    let set = &out["resultSet"];
    assert!(set["resultSetId"].as_str().unwrap().starts_with("fr_"));
    assert_eq!(set["csvFormat"], json!({"quoteEscape":"\"\""}));
    assert_eq!(
        set["sampleRows"],
        json!([["1", "Ada, Z", "M", "", "true", "31.2", "2022-01-12"]])
    );
    assert_eq!(
        set["columns"],
        json!([
            {"index":0,"name":"id","typeName":"integer"},{"index":1,"name":"Name","typeName":"text"},
            {"index":2,"name":"Name_1","typeName":"text"},{"index":3,"name":"C4","typeName":"text"},
            {"index":4,"name":"ok","typeName":"boolean"},{"index":5,"name":"price","typeName":"double precision"},
            {"index":6,"name":"date","typeName":"text"}
        ])
    );
    let outside = tempfile::tempdir()?;
    let path = outside.path().join("other.csv");
    fs::write(&path, "x,y\n1,2\n")?;
    assert!(
        call(
            &e,
            "inspect_import_file",
            json!({"source":{"filePath":path}})
        )
        .await
        .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn manual_charset_quoting_and_json_inputs_preserve_values() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let csv = root.path().join("rows.txt");
    fs::write(
        &csv,
        b"row;title;cost\r\none; 'caf\xe9' ;3.5\r\ntwo;'multi\r\nline';null\r\n",
    )?;
    let source = json!({"filePath":csv,"charset":"ISO-8859-1","firstColumnIsHeader":true,
    "csvFormat":{"valueSeparator":";","recordSeparator":"\r\n","quote":"'","quoteEscape":"''","nullText":"null","trimWhitespace":true}});
    let out = call(&e, "inspect_import_file", json!({"source":source})).await?;
    assert_eq!(out["resultSet"]["csvFormat"], source["csvFormat"]);
    assert!(out["filePreview"].as_str().unwrap().contains("café"));
    assert_eq!(out["resultSet"]["columns"][0]["name"], "title");
    assert_eq!(out["resultSet"]["sampleRows"][0][0], "café");
    let data = root.path().join("sample.json");
    fs::write(
        &data,
        r#"[{"name":"Ada","id":1},{"name":"Bob","id":2,"other":true}]"#,
    )?;
    let out = call(
        &e,
        "inspect_import_file",
        json!({"source":{"filePath":data}}),
    )
    .await?;
    assert_eq!(out["resultSet"]["columns"].as_array().unwrap().len(), 3);
    assert_eq!(out["resultSet"]["sampleRows"].as_array().unwrap().len(), 2);
    assert!(
        call(
            &e,
            "inspect_import_file",
            json!({"source":{"filePath":data,"firstColumnIsHeader":false}})
        )
        .await
        .is_err()
    );
    fs::write(&csv, b"%PDF-1.6\0\0")?;
    assert!(
        call(
            &e,
            "inspect_import_file",
            json!({"source":{"filePath":csv}})
        )
        .await
        .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn query_inspection_paging_and_preview_exports_share_one_immutable_source() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let list = call(&e, "list_data_extractors", json!({})).await?;
    let formats = list["extractors"].as_array().unwrap();
    for fmt in [
        "CSV",
        "TSV",
        "JSON",
        "Excel (xlsx)",
        "SQL Inserts",
        "Markdown",
        "XML",
    ] {
        assert!(formats.iter().any(|f| f["extractorName"] == fmt), "{list}");
    }
    let Some(id) = configure(&e, "PostgreSQL", "POSTGRES").await? else {
        return Ok(());
    };
    let result = call(
        &e,
        "execute_sql_query",
        query(&id, "select id,name,active from demo.people order by id"),
    )
    .await?;
    let rs = &result["resultSetId"];
    let data = call(
        &e,
        "inspect_import_query",
        json!({"resultSetId":rs,"sampleRowLimit":2}),
    )
    .await?;
    assert_eq!(data["resultSet"]["resultSetId"], *rs);
    assert_eq!(data["resultSet"]["columns"][1]["name"], "name");
    assert_eq!(data["resultSet"]["sampleRows"][0][1], "Ada");
    assert_eq!(data["resultSet"]["sampleRows"].as_array().unwrap().len(), 2);
    let mut export = json!({"resultSetId":rs,"extractorName":"CSV","fileName":"people","exportConfig":{"excludedColumnIndices":[2],"addColumnHeader":true}});
    let preview = call(&e, "export_query_result", export.clone()).await?;
    assert_eq!(preview["preview"], true);
    assert_eq!(preview["rowCount"], 3);
    assert!(
        preview["filePath"]
            .as_str()
            .unwrap()
            .ends_with("people_preview.csv")
    );
    assert_eq!(
        fs::read_to_string(root.path().join("people_preview.csv"))?,
        "id,name\n1,Ada\n2,\"Z, \"\"Z\"\"\"\n3,小明\n"
    );
    export["preview"] = false.into();
    fs::write(root.path().join("people.csv"), "preserve")?;
    let full = call(&e, "export_query_result", export.clone()).await?;
    assert_eq!(
        full["filePath"],
        root.path().join("people_v1.csv").to_string_lossy().as_ref()
    );
    assert_eq!(
        fs::read_to_string(root.path().join("people.csv"))?,
        "preserve"
    );
    export["fileName"] = "../outside".into();
    assert!(
        call(&e, "export_query_result", export.clone())
            .await
            .is_err()
    );
    export["fileName"] = "report".into();
    export["exportConfig"] = json!({});
    for f in formats {
        export["extractorName"] = f["extractorName"].clone();
        let file = call(&e, "export_query_result", export.clone()).await?;
        let path = Path::new(file["filePath"].as_str().unwrap());
        assert_eq!(path.parent(), Some(root.path()));
        assert!(path.metadata()?.len() > 0);
        if f["extractorName"] == "JSON" {
            let json: Value = serde_json::from_slice(&fs::read(path)?)?;
            assert_eq!(json[0], json!({"id":1,"name":"Ada","active":true}));
        }
        if f["extractorName"] == "Excel (xlsx)" {
            let again = call(
                &e,
                "inspect_import_file",
                json!({"source":{"filePath":path,"firstRowIsHeader":true}}),
            )
            .await?;
            assert_eq!(again["resultSet"]["columns"][1]["name"], "name");
            assert_eq!(again["resultSet"]["sampleRows"][2][1], "小明");
        }
    }
    Ok(())
}

#[tokio::test]
async fn parquet_with_unicode_and_nulls_is_copied_into_an_isolated_reader() -> Result<()> {
    let Some(bin) = std::env::var_os("RIVO_DUCKDB") else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let status=std::process::Command::new(bin).current_dir(root.path()).env_clear().env("HOME",root.path())
        .args(["-no-init","-batch","-bail",":memory:","COPY (SELECT 3 AS id, '小明' AS name, null::INTEGER AS score) TO 'sample.parquet' (FORMAT PARQUET)"]).status()?;
    assert!(status.success());
    let path = root.path().join("sample.parquet");
    let result = call(
        &e,
        "inspect_import_file",
        json!({"source":{"filePath":path}}),
    )
    .await?;
    assert_eq!(result["resultSet"]["loaderId"], "Parquet");
    let cells = result["resultSet"]["sampleRows"][0].as_array().unwrap();
    assert!(cells.contains(&json!("小明")) && cells.contains(&json!("3")));
    assert!(result["filePreview"].is_null());
    Ok(())
}
