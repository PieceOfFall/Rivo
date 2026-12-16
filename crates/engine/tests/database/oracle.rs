//! The general Oracle login needs SELECT on dual. Only the separate, opt-in
//! fixture login may create tables in its own test schema.
use super::*;
use anyhow::{Context, ensure};

#[tokio::test]
async fn native_types_unicode_nulls_and_paged_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = open(dir.path(), false)?;
    let Some(id) = configure(&e, "Oracle", "ORACLE").await? else {
        return Ok(());
    };
    let page = command(
        &e,
        &id,
        "select -1234.5 as AMOUNT, '小明' as LABEL, CAST(NULL AS VARCHAR2(9)) as EMPTY_CELL, \
         HEXTORAW('00FF') as TOKEN, DATE '2024-02-29' as BIRTH, \
         TIMESTAMP '2024-02-29 12:34:56.123456' as EVENT_TIME from dual",
    )
    .await?;
    let csv = page["text"].as_str().context("missing typed result")?;
    assert!(csv.contains("-1234.5,小明,NULL,0x00ff,2024-02-29"), "{csv}");
    assert!(csv.contains("12:34:56.123456"), "{csv}");
    let data = command(
        &e,
        &id,
        "SELECT 1 AS ID FROM DUAL UNION ALL SELECT 2 FROM DUAL ORDER BY ID",
    )
    .await?;
    let one = call(
        &e,
        "fetch_query_result",
        json!({"offset":0,"pageSize":1,
        "resultSetId":data["resultSetId"]}),
    )
    .await?;
    assert_eq!(one["text"], "ID\n1", "{one}");
    assert_eq!(one["nextOffset"], 1);
    let two = call(
        &e,
        "fetch_query_result",
        json!({"offset":1,"pageSize":1,
        "resultSetId":data["resultSetId"]}),
    )
    .await?;
    assert_eq!(two["text"], "ID\n2", "{two}");
    assert_eq!(two["hasNext"], false);
    Ok(())
}

fn fixture_table() -> String {
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    format!("RIVO_{}", suffix[..16].to_ascii_uppercase())
}

async fn check_table(
    e: &Arc<Engine>,
    id: &str,
    root: &std::path::Path,
    schema: &str,
    table: &str,
) -> Result<()> {
    let scope = json!({"connectionId":id,"schemaName":schema,"databaseName":""});
    let schemas = call(e, "list_database_schemas", json!({"connectionId":id})).await?;
    ensure!(
        schemas["schemas"]
            .as_array()
            .context("missing schemas")?
            .iter()
            .any(|s| s["schemaName"] == schema && s["databaseName"] == ""),
        "missing test schema"
    );
    let introspected = call(e, "introspect_schema", scope.clone()).await?;
    ensure!(introspected["isIntrospected"] == true, "{introspected}");
    let mut args = scope.clone();
    args["kind"] = "table".into();
    let list = call(e, "list_schema_objects", args.clone()).await?;
    ensure!(
        list["schemaObjects"]
            .as_array()
            .context("objects")?
            .iter()
            .any(|item| item["name"] == table && item["kind"] == "table"),
        "test table missing"
    );
    args["objectName"] = table.into();
    let info = call(e, "get_database_object_description", args).await?;
    let ddl = info["definitions"][0]
        .as_str()
        .context("missing table definition")?
        .to_uppercase();
    ensure!(
        ddl.contains("PRIMARY KEY") && ddl.contains("VARCHAR2") && ddl.contains("NOT NULL"),
        "{ddl}"
    );
    let path = root.join("people.csv");
    std::fs::write(&path, "code,label\n1,Lina\n2,小明\n2,duplicate\n3,O'Neil\n")?;
    let source = call(
        e,
        "inspect_import_file",
        json!({"source":{"filePath":path,"firstRowIsHeader":true}}),
    )
    .await?;
    let mut target = scope;
    target["tableName"] = table.into();
    let mut request = json!({"resultSetId":source["resultSet"]["resultSetId"],"target":target,
        "columnMappings":[{"sourceColumn":"code","targetColumn":"ID"},
                          {"sourceColumn":"label","targetColumn":"NAME"}]});
    let mut invalid = request.clone();
    invalid["columnMappings"][1]["targetColumn"] = "UNKNOWN".into();
    ensure!(
        call(e, "import_data", invalid).await.is_err(),
        "Invalid mapping accepted"
    );
    let mut locked = request.clone();
    locked["options"] =
        json!({"disableConstraintsAndLockTable":true,"insertInconvertibleAsNull":false});
    ensure!(
        call(e, "import_data", locked).await.is_err(),
        "Unsafe lock mode accepted"
    );
    let count = command(e, id, &format!("SELECT COUNT(*) AS N FROM {table}")).await?;
    ensure!(count["text"] == "N\n0", "Preflight wrote rows: {count}");
    let result = call(e, "import_data", request.clone()).await?;
    ensure!(
        result["rowsInserted"] == 3 && result["rowsFailed"] == 1,
        "{result}"
    );
    ensure!(
        result["errorSampleMessages"][0]
            .as_str()
            .is_some_and(|s| s.starts_with("4: ") && s.contains("ORA-00001")),
        "{result}"
    );
    // The second row triggers a non-recoverable Oracle expression error.
    // Neither row in this batch may remain visible in a new connection.
    std::fs::write(&path, "code,label\n4,pending\n5,invalid\n")?;
    let again = call(
        e,
        "inspect_import_file",
        json!({"source":{"filePath":path,"firstRowIsHeader":true}}),
    )
    .await?;
    request["resultSetId"] = again["resultSet"]["resultSetId"].clone();
    let err = call(e, "import_data", request)
        .await
        .err()
        .context("Expected Oracle to abort the batch")?;
    ensure!(
        err.to_string().contains("ORA-01476"),
        "Unexpected error {err}"
    );

    let text = command(
        e,
        id,
        &format!("SELECT ID, NAME, MARKER FROM {table} ORDER BY ID"),
    )
    .await?;
    ensure!(
        text["text"] == "ID,NAME,MARKER\n1,Lina,7\n2,小明,7\n3,O'Neil,7",
        "{text}"
    );
    target["maxRowCount"] = 1.into();
    let page = call(e, "preview_table_data", target).await?;
    ensure!(page["hasNext"] == true && page["nextOffset"] == 1, "{page}");
    Ok(())
}

#[tokio::test]
async fn schema_discovery_preview_and_transactional_import() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = open(dir.path(), true)?;
    let Some(id) = configure(&e, "Oracle", "ORACLE_FIXTURE").await? else {
        return Ok(());
    };
    let owner = command(&e, &id, "SELECT USER AS OWNER_NAME FROM DUAL").await?;
    let schema = owner["text"]
        .as_str()
        .and_then(|s| s.lines().nth(1))
        .context("schema name")?;
    let table = fixture_table();
    let ddl = format!(
        "CREATE TABLE {table} (ID NUMBER(10) PRIMARY KEY, \
                     NAME VARCHAR2(80) NOT NULL, MARKER NUMBER(4) DEFAULT 7 NOT NULL, \
                     CHECK (1 / (ID - 5) <> 0))"
    );
    command(&e, &id, &ddl).await?;
    let outcome = check_table(&e, &id, dir.path(), schema, &table).await;
    command(&e, &id, &format!("DROP TABLE {table}")).await?;
    outcome
}

#[tokio::test]
async fn a_fresh_read_only_snapshot_sees_immediately_committed_oracle_ddl() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = open(dir.path(), true)?;
    let Some(id) = configure(&e, "Oracle", "ORACLE_FIXTURE").await? else {
        return Ok(());
    };
    // No sleep or metadata lookup between Oracle's implicit DDL commit and
    // opening a READ ONLY transaction on another physical connection.
    for _ in 0..3 {
        let table = fixture_table();
        command(&e, &id, &format!("CREATE TABLE {table} (ID NUMBER(10))")).await?;
        let result = call(
            &e,
            "execute_sql_query",
            query(&id, &format!("SELECT COUNT(*) AS N FROM {table}")),
        )
        .await;
        command(&e, &id, &format!("DROP TABLE {table}")).await?;
        let rows = result?;
        ensure!(rows["text"] == "N\n0", "Read after DDL failed {rows}");
    }
    Ok(())
}
