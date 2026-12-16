use super::*;

fn scope(id: &str, db: &str, schema: &str) -> Value {
    json!({"connectionId":id,"databaseName":db,"schemaName":schema})
}

#[tokio::test]
async fn sql_object_discovery_respects_introspection_and_column_order() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    for (name, var, db, schema) in [
        ("PostgreSQL", "POSTGRES", "rivolab", "demo"),
        ("MySQL", "MYSQL", "", "rivolab"),
    ] {
        let Some(id) = configure(&e, name, var).await? else {
            continue;
        };
        let base = scope(&id, db, schema);
        let schemas = call(&e, "list_database_schemas", json!({"connectionId":id})).await?;
        assert!(
            schemas["schemas"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["databaseName"] == db
                    && s["schemaName"] == schema
                    && s["isIntrospected"] == false),
            "{schemas}"
        );
        let kinds = call(&e, "list_schema_object_kinds", json!({"connectionId":id})).await?;
        assert!(
            kinds["objectKinds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|k| k["code"] == "table")
        );
        let mut list = base.clone();
        list["kind"] = "table".into();
        let empty = call(&e, "list_schema_objects", list.clone()).await?;
        assert_eq!(empty["schemaObjects"], json!([]));
        let schema_info = call(&e, "introspect_schema", base.clone()).await?;
        assert_eq!(schema_info["isIntrospected"], true, "{schema_info}");
        assert_eq!(schema_info["schemaName"], schema);
        let tables = call(&e, "list_schema_objects", list.clone()).await?;
        let objects = tables["schemaObjects"].as_array().unwrap();
        assert!(
            objects
                .iter()
                .any(|o| o["name"] == "people" && o["kind"] == "table"),
            "{tables}"
        );
        assert!(!objects.iter().any(|o| o["name"] == "active_people"));
        let mut describe = list;
        describe["objectName"] = "people".into();
        let desc = call(&e, "get_database_object_description", describe.clone()).await?;
        let info = desc["definitions"][0].as_str().unwrap().to_lowercase();
        assert!(
            info.contains("primary key")
                && info.contains("not null")
                && info.contains("varchar")
                && info.find("id") < info.find("name"),
            "{info}"
        );
        describe["objectName"] = "missing".into();
        assert_eq!(
            call(&e, "get_database_object_description", describe).await?["definitions"],
            json!([])
        );
        let mut preview = base.clone();
        preview["tableName"] = "people".into();
        preview["maxRowCount"] = 1.into();
        let first = call(&e, "preview_table_data", preview.clone()).await?;
        assert_eq!(
            first["text"].as_str().unwrap().lines().count(),
            2,
            "{first}"
        );
        assert_eq!(first["hasNext"], true);
        let rest = call(
            &e,
            "fetch_query_result",
            json!({"resultSetId":first["resultSetId"],"offset":1,"pageSize":10}),
        )
        .await?;
        assert!(rest["text"].as_str().unwrap().lines().count() >= 3);
        preview["tableName"] = "people; select 1".into();
        assert!(call(&e, "preview_table_data", preview).await.is_err());
        let schemas = call(&e, "list_database_schemas", json!({"connectionId":id})).await?;
        assert!(
            schemas["schemas"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["schemaName"] == schema && s["isIntrospected"] == true)
        );
    }
    Ok(())
}

#[tokio::test]
async fn document_collections_and_redis_keys_can_be_inspected_and_previewed() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    for (name, var, db, obj, kind) in [
        ("MongoDB", "MONGO", "rivolab", "people", "collection"),
        ("Redis", "REDIS", "0", "user:1", "key"),
    ] {
        let Some(id) = configure(&e, name, var).await? else {
            continue;
        };
        let base = scope(&id, db, "");
        let schemas = call(&e, "list_database_schemas", json!({"connectionId":id})).await?;
        assert!(
            schemas["schemas"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["databaseName"] == db),
            "{schemas}"
        );
        call(&e, "introspect_schema", base.clone()).await?;
        let all = call(&e, "list_schema_objects", base.clone()).await?;
        assert!(
            all["schemaObjects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["name"] == obj && o["kind"] == kind),
            "{all}"
        );
        let mut desc = base.clone();
        desc["objectName"] = obj.into();
        desc["kind"] = kind.into();
        let data = call(&e, "get_database_object_description", desc).await?;
        assert!(
            data["definitions"][0].as_str().unwrap().contains("name"),
            "{data}"
        );
        let mut preview = base;
        preview["tableName"] = obj.into();
        assert!(
            call(&e, "preview_table_data", preview).await?["text"]
                .as_str()
                .unwrap()
                .contains("Ada")
        );
    }
    Ok(())
}

#[tokio::test]
async fn metadata_calls_check_connection_and_limit_before_touching_the_network() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let e = open(tmp.path(), false)?;
    let failure = call(
        &e,
        "list_database_schemas",
        json!({"connectionId":"missing"}),
    )
    .await
    .unwrap_err();
    assert_eq!(
        failure.to_string(),
        "Couldn't find connection with specified id"
    );
    let mut args = scope("missing", "", "");
    args["tableName"] = "people".into();
    for value in [0, 1001] {
        args["maxRowCount"] = value.into();
        let err = call(&e, "preview_table_data", args.clone())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("1000"), "{err}");
    }
    Ok(())
}

#[tokio::test]
async fn explicit_introspection_reloads_objects_created_in_a_different_session() -> Result<()> {
    let reader_root = tempfile::tempdir()?;
    let writer_root = tempfile::tempdir()?;
    let reader = open(reader_root.path(), false)?;
    let writer = open(writer_root.path(), true)?;
    for (kind, var, db, schema) in [
        ("PostgreSQL", "POSTGRES", "rivolab", "demo"),
        ("MySQL", "MYSQL", "", "rivolab"),
        ("Redis", "REDIS", "0", ""),
    ] {
        let Some(id) = configure(&reader, kind, var).await? else {
            continue;
        };
        let write = configure(&writer, kind, var).await?.unwrap();
        let ns = scope(&id, db, schema);
        let name = format!("rivo_refresh_{}", uuid::Uuid::new_v4().simple());
        let (add, remove) = if kind == "Redis" {
            (format!("SET {name} sample EX 120"), format!("DEL {name}"))
        } else {
            (
                format!("CREATE TABLE {schema}.{name}(id int PRIMARY KEY)"),
                format!("DROP TABLE {schema}.{name}"),
            )
        };
        let visible = async || -> Result<bool> {
            let result = call(&reader, "list_schema_objects", ns.clone()).await?;
            Ok(result["schemaObjects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["name"] == name))
        };
        call(&reader, "introspect_schema", ns.clone()).await?;
        command(&writer, &write, &add).await?;
        let observed: Result<_> = async {
            let cached = visible().await?;
            call(&reader, "introspect_schema", ns.clone()).await?;
            Ok((cached, visible().await?))
        }
        .await;
        command(&writer, &write, &remove).await?;
        assert_eq!(observed?, (false, true), "{kind}");
        call(&reader, "introspect_schema", ns.clone()).await?;
        assert!(!visible().await?, "{kind}");
    }
    Ok(())
}
