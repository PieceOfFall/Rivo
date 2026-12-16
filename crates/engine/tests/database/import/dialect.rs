//! A compatibility preview can omit malformed rows. Never import that
//! projection as if it represented every source record.
use super::*;

#[tokio::test]
async fn preview_with_skipped_records_cannot_silently_insert_a_subset() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), true)?;
    let csv = root.path().join("irregular.csv");
    fs::write(&csv, "code,title,note\n1,One,x\n2,Two\n")?;
    let report = call(
        &e,
        "inspect_import_file",
        json!({"source":{"filePath":csv,"csvFormat":{
        "valueSeparator":",","recordSeparator":"\n","quote":"\"","quoteEscape":"\"\"",
        "nullText":"NULL","trimWhitespace":false}}}),
    )
    .await?;
    let token = &report["resultSet"]["resultSetId"];
    let mut results = Vec::new();
    for (kind, var, db, schema) in [
        ("PostgreSQL", "POSTGRES", "rivolab", "demo"),
        ("MySQL", "MYSQL", "", "rivolab"),
    ] {
        let Some(id) = configure(&e, kind, var).await? else {
            continue;
        };
        let table = format!("rivo_dialect_{}", uuid::Uuid::new_v4().simple());
        let full = format!("{schema}.{table}");
        command(
            &e,
            &id,
            &format!("create table {full}(id integer primary key, name varchar(40) not null)"),
        )
        .await?;
        let check = async {
            call(
                &e,
                "introspect_schema",
                json!({"connectionId":id,"databaseName":db,"schemaName":schema}),
            )
            .await?;
            let outcome = call(&e, "import_data", mapping(&id, db, schema, &table, token)).await;
            let count = command(&e, &id, &format!("select count(*) as n from {full}")).await?;
            Ok::<_, anyhow::Error>((kind, outcome, count))
        }
        .await;
        command(&e, &id, &format!("drop table {full}")).await?;
        results.push(check?);
    }
    for (kind, result, count) in results {
        assert_eq!(count["text"], "n\n0", "{kind}: {count}");
        let message = result.unwrap_err().to_string();
        assert!(
            message.contains("1 row") && message.contains("column"),
            "{kind}: {message}"
        );
    }
    Ok(())
}
