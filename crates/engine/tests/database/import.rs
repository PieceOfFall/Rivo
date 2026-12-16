mod dialect;
mod locks;
use super::*;
use std::{fs, path::Path};

async fn sample(e: &Arc<Engine>, root: &Path, data: &str) -> Result<Value> {
    let csv = root.join("users.csv");
    fs::write(&csv, data)?;
    let inspected = call(
        e,
        "inspect_import_file",
        json!({"source":{"filePath":csv,"firstRowIsHeader":true},"sampleRowLimit":1}),
    )
    .await?;
    fs::write(&csv, "Change after inspection must not redirect the import")?;
    Ok(inspected["resultSet"]["resultSetId"].clone())
}

fn mapping(id: &str, db: &str, ns: &str, table: &str, rs: &Value) -> Value {
    json!({"target":{"connectionId":id,"databaseName":db,"schemaName":ns,"tableName":table},
        "resultSetId":rs,"columnMappings":[
            {"sourceColumn":"code","targetColumn":"id","inferredTargetType":"untrusted"},
            {"sourceColumn":"title","targetColumn":"name","mismatch":{"kind":"TYPE_NOT_CONVERTIBLE","level":"BLOCKER"}}
        ],"excludedSourceColumns":["note"]})
}

#[tokio::test]
async fn import_is_forbidden_by_default_before_any_io() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let msg = call(
        &e,
        "import_data",
        mapping("fake", "db", "ns", "t", &json!("absent")),
    )
    .await
    .unwrap_err();
    assert!(msg.to_string().contains("--allow-database-write"), "{msg}");
    Ok(())
}

#[tokio::test]
async fn file_mapping_is_total_preflight_is_atomic_and_failed_rows_are_identifiable() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let e = open(root.path(), true)?;
    let rs = sample(
        &e,
        root.path(),
        "code,title,note\n1,O'Neil,x\n2,你好,x\n2,Duplicate,x\n3,Carol,x\n",
    )
    .await?;
    for (kind, var, db, ns) in [
        ("PostgreSQL", "POSTGRES", "rivolab", "demo"),
        ("MySQL", "MYSQL", "", "rivolab"),
    ] {
        let Some(id) = configure(&e, kind, var).await? else {
            continue;
        };
        let table = format!("rivo_import_{}", uuid::Uuid::new_v4().simple());
        let full = format!("{ns}.{table}");
        command(&e,&id,&format!("create table {full}(id integer primary key, name varchar(80) not null, marker int not null default 7)")).await?;
        let request = mapping(&id, db, ns, &table, &rs);
        let msg = call(&e, "import_data", request.clone()).await.unwrap_err();
        assert!(msg.to_string().contains("introspect"), "{msg}");
        call(
            &e,
            "introspect_schema",
            json!({"connectionId":id,"databaseName":db,"schemaName":ns}),
        )
        .await?;
        for (path, v) in [
            ("/columnMappings/1/targetColumn", json!("unknown")),
            ("/columnMappings/1/sourceColumn", json!("code")),
            ("/columnMappings/1/targetColumn", json!("id")),
            ("/excludedSourceColumns", json!([])),
            ("/excludedSourceColumns", json!(["note", "title"])),
            ("/target/tableName", json!("people; wrong")),
        ] {
            let mut bad = request.clone();
            *bad.pointer_mut(path).unwrap() = v;
            assert!(call(&e, "import_data", bad).await.is_err(), "{path}");
        }
        let mut missing = request.clone();
        missing["columnMappings"].as_array_mut().unwrap().pop();
        missing["excludedSourceColumns"] = json!(["note", "title"]);
        assert!(call(&e, "import_data", missing).await.is_err());
        let before = command(&e, &id, &format!("select count(*) as n from {full}")).await?;
        assert_eq!(before["text"], "n\n0");
        let result = call(&e, "import_data", request.clone()).await?;
        assert_eq!(result["rowsInserted"], 3, "{result}");
        assert_eq!(result["rowsFailed"], 1, "{result}");
        assert_eq!(result["targetTable"], table);
        assert_eq!(result["errorSampleMessages"].as_array().unwrap().len(), 1);
        assert!(
            result["errorSampleMessages"][0]
                .as_str()
                .unwrap()
                .starts_with("4: ")
        );
        assert!(!result.to_string().contains("untrusted"));
        let file = Path::new(result["errorFilePath"].as_str().unwrap());
        assert!(file.starts_with(root.path()));
        let errors = fs::read_to_string(file)?;
        assert!(errors.contains("4: ") && !errors.contains("Duplicate,x"));
        let rows = command(
            &e,
            &id,
            &format!("select id,name,marker from {full} order by id"),
        )
        .await?;
        assert_eq!(
            rows["text"],
            "id,name,marker\n1,O'Neil,7\n2,你好,7\n3,Carol,7"
        );
        command(&e, &id, &format!("drop table {full}")).await?;
    }
    Ok(())
}

#[tokio::test]
async fn queries_are_reexecuted_on_the_original_revision_and_nullable_values_are_converted()
-> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), true)?;
    let Some(pg) = configure(&e, "PostgreSQL", "POSTGRES").await? else {
        return Ok(());
    };
    let Some(my) = configure(&e, "MySQL", "MYSQL").await? else {
        return Ok(());
    };
    let table = format!("rivo_query_{}", uuid::Uuid::new_v4().simple());
    command(
        &e,
        &pg,
        &format!("create table demo.{table} (code int, title varchar(20),note varchar(10))"),
    )
    .await?;
    command(
        &e,
        &my,
        &format!("create table {table} (id int primary key, name int)"),
    )
    .await?;
    let q = command(&e, &pg, &format!("select * from demo.{table}")).await?;
    command(
        &e,
        &pg,
        &format!("insert into demo.{table} values (7,'23','one'),(8,'invalid','two')"),
    )
    .await?;
    call(
        &e,
        "introspect_schema",
        json!({"connectionId":my,"databaseName":"","schemaName":"rivolab"}),
    )
    .await?;
    let mut args = mapping(&my, "", "rivolab", &table, &q["resultSetId"]);
    args["options"] =
        json!({"insertInconvertibleAsNull":true,"disableConstraintsAndLockTable":false});
    let result = call(&e, "import_data", args.clone()).await?;
    assert_eq!(result["rowsInserted"], 2, "{result}");
    let rows = command(&e, &my, &format!("select * from {table} order by id")).await?;
    assert_eq!(rows["text"], "id,name\n7,23\n8,NULL");
    call(&e,"edit_database_connection",json!({"connectionId":pg,"dbms":"PostgreSQL","url":std::env::var("RIVO_TEST_POSTGRES")?,"needToCheckDs":false})).await?;
    assert!(
        call(&e, "import_data", args)
            .await
            .unwrap_err()
            .to_string()
            .contains("changed")
    );
    command(&e, &my, &format!("drop table {table}")).await?;
    command(&e, &pg, &format!("drop table demo.{table}")).await?;
    Ok(())
}

#[tokio::test]
async fn importing_beyond_the_preview_window_reads_the_complete_inspected_snapshot() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), true)?;
    let mut content = String::from("code,title,note\r\n");
    for n in 1..=1204 {
        content.push_str(&format!("{n},项目{n},unused\r\n"));
    }
    // sample() starts with a one-row preview, then replaces the file on disk.
    let rs = sample(&e, root.path(), &content).await?;
    let preview = call(
        &e,
        "inspect_import_query",
        json!({"resultSetId":rs,"sampleRowLimit":5000}),
    )
    .await?;
    assert_eq!(
        preview["resultSet"]["sampleRows"].as_array().unwrap().len(),
        1000
    );

    for (kind, var, db, schema) in [
        ("PostgreSQL", "POSTGRES", "rivolab", "demo"),
        ("MySQL", "MYSQL", "", "rivolab"),
    ] {
        let Some(id) = configure(&e, kind, var).await? else {
            continue;
        };
        let table = format!("rivo_window_{}", uuid::Uuid::new_v4().simple());
        let full = format!("{schema}.{table}");
        command(
            &e,
            &id,
            &format!("create table {full}(id integer primary key, name varchar(40) not null)"),
        )
        .await?;
        let imported = async {
            call(
                &e,
                "introspect_schema",
                json!({"connectionId":id,"databaseName":db,"schemaName":schema}),
            )
            .await?;
            let response = call(&e, "import_data", mapping(&id, db, schema, &table, &rs)).await?;
            let counts = command(&e, &id, &format!("select count(*) as n from {full}")).await?;
            let last = command(&e, &id, &format!("select name from {full} where id=1204")).await?;
            Ok::<_, anyhow::Error>((response, counts, last))
        }
        .await;
        command(&e, &id, &format!("drop table {full}")).await?;
        let (response, counts, last) = imported?;
        assert_eq!(response["rowsInserted"], 1204, "{kind}: {response}");
        assert_eq!(response["rowsFailed"], 0, "{kind}: {response}");
        assert_eq!(counts["text"], "n\n1204", "{kind}");
        assert_eq!(last["text"], "name\n项目1204", "{kind}");
    }
    Ok(())
}
