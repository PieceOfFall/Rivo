use super::*;
use std::time::Duration;

#[tokio::test]
async fn missing_sessions_and_results_match_the_reference() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let e = open(tmp.path(), false)?;
    let missing = call(
        &e,
        "fetch_query_result",
        json!({"resultSetId":"fake","offset":0}),
    )
    .await?;
    assert_eq!(
        missing,
        json!({"resultSetId":"fake","hasNext":false,"errorMessage":"Attempt to fetch query result has failed: Query result set was not found"})
    );
    let err = call(&e, "cancel_sql_query", json!({"sessionId":12345}))
        .await
        .unwrap_err();
    assert_eq!(err.to_string(), "Couldn't find database session");
    Ok(())
}

#[tokio::test]
async fn query_pages_are_stable_across_fetches_and_isolated_by_project() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let Some(id) = configure(&e, "PostgreSQL", "POSTGRES").await? else {
        return Ok(());
    };
    let mut args = query(&id, "select id,name,active,score from people order by id");
    args["schemaName"] = "demo".into();
    args["databaseName"] = "rivolab".into();
    let page = call(&e, "execute_sql_query", args).await?;
    assert!(page["errorMessage"].is_null(), "{page}");
    let text = page["text"].as_str().unwrap();
    assert!(
        text.contains("id,name,active,score")
            && text.contains("Ada")
            && text.contains("小明")
            && text.contains("\"Z, \"\"Z\"\"\""),
        "{page}"
    );
    let rs = page["resultSetId"].as_str().unwrap();
    let next = json!({"resultSetId":rs,"offset":1,"pageSize":1});
    let one = call(&e, "fetch_query_result", next.clone()).await?;
    assert_eq!(one["nextOffset"], 2);
    assert_eq!(one["hasNext"], true);
    let row = one["text"].as_str().unwrap();
    assert!(!row.contains("Ada") && !row.contains("小明") && row.contains("\"Z, \"\"Z\"\"\""));
    let other = tempfile::tempdir()?;
    let other = open(other.path(), true)?;
    let miss = call(&other, "fetch_query_result", next).await?;
    assert!(!miss["errorMessage"].is_null());
    let big = call(
        &e,
        "execute_sql_query",
        query(&id, "select i from generate_series(1,1300) i"),
    )
    .await?;
    assert_eq!(big["hasNext"], true, "{big}");
    let offset = big["nextOffset"].as_u64().unwrap();
    let later = call(
        &e,
        "fetch_query_result",
        json!({"resultSetId":big["resultSetId"],"offset":offset,"pageSize":2}),
    )
    .await?;
    assert_eq!(later["nextOffset"], offset + 2);
    Ok(())
}

#[tokio::test]
async fn read_only_rejects_writes_and_stacked_queries_before_contacting_a_database() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let e = open(tmp.path(), false)?;
    for (kind, url, statements) in [
        (
            "PostgreSQL",
            "jdbc:postgresql://127.0.0.1:1/none",
            vec![
                "delete from people",
                "with x as (delete from people returning id) select * from x",
                "select 1; insert into people values(1)",
                "select * into copy from people",
                "select * from people for update",
            ],
        ),
        (
            "MySQL",
            "jdbc:mysql://127.0.0.1:1/none",
            vec![
                "update people set name='other'",
                "select 1 into outfile 'example'",
                "/*!50000 delete from people */",
            ],
        ),
        (
            "Oracle",
            "jdbc:oracle:thin:@//127.0.0.1:1/none",
            vec!["truncate table people", "begin null; end;"],
        ),
        (
            "Redis",
            "redis://127.0.0.1:1/0",
            vec!["SET some data", "FLUSHDB", "EVAL foo 0"],
        ),
        (
            "MongoDB",
            "mongodb://127.0.0.1:1/none",
            vec![
                r#"{"delete":"people","deletes":[]}"#,
                r#"{"aggregate":"people","pipeline":[{"$out":"other"}]}"#,
            ],
        ),
    ] {
        let diag = call(
            &e,
            "create_database_connection",
            json!({"name":kind,"dbms":kind,"url":url,"needToCheckDs":false}),
        )
        .await?;
        let id = diag["connectionInfo"]
            .as_str()
            .unwrap()
            .strip_prefix("ConnectionId: ")
            .unwrap();
        for sql in statements {
            let result = call(&e, "execute_sql_query", query(id, sql)).await?;
            let error = result["errorMessage"].as_str().unwrap();
            assert!(
                error.contains("read-only")
                    || error.contains("single")
                    || error.contains("Unsupported"),
                "{kind} {sql} {error}"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn read_queries_work_on_each_native_backend() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let e = open(tmp.path(), false)?;
    for (kind, env, q, text) in [
        (
            "MySQL",
            "MYSQL",
            "select id, name from people order by id",
            "Ada",
        ),
        ("Redis", "REDIS", "GET greeting", "你好"),
        (
            "MongoDB",
            "MONGO",
            r#"{"find":"people","filter":{"active":true},"sort":{"_id":1}}"#,
            "小明",
        ),
        ("Oracle", "ORACLE", "select 42 as n from dual", "42"),
    ] {
        let Some(id) = configure(&e, kind, env).await? else {
            continue;
        };
        let out = call(&e, "execute_sql_query", query(&id, q)).await?;
        assert!(
            out["text"].as_str().is_some_and(|s| s.contains(text)),
            "{kind} {out}"
        );
        let history = call(&e, "list_recent_sql_queries", json!({"connectionId":id})).await?;
        assert_eq!(history["queries"][0]["status"], "SUCCESS", "{history}");
    }
    Ok(())
}

#[tokio::test]
async fn running_query_is_visible_and_cancellable_by_session() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), false)?;
    let Some(id) = configure(&e, "PostgreSQL", "POSTGRES").await? else {
        return Ok(());
    };
    let other = e.clone();
    let args = query(&id, "select pg_sleep(20) /* rivo-cancel-check */");
    let active = tokio::spawn(async move { call(&other, "execute_sql_query", args).await });
    let pending = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let response = call(&e, "list_recent_sql_queries", json!({"connectionId":id}))
                .await
                .unwrap();
            let item = &response["queries"][0];
            if item["state"] == "RUNNING" {
                break item["sessionId"].clone();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    tokio::time::sleep(Duration::from_millis(160)).await;
    call(&e, "cancel_sql_query", json!({"sessionId":pending})).await?;
    let stopped = tokio::time::timeout(Duration::from_secs(4), active).await???;
    assert!(
        stopped["errorMessage"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("cancel"),
        "{stopped}"
    );
    let history = call(&e, "list_recent_sql_queries", json!({"connectionId":id})).await?;
    assert_eq!(history["queries"][0]["status"], "CANCELLED", "{history}");
    let check=call(&e,"execute_sql_query",query(&id,"select count(*) from pg_stat_activity where state='active' and pid<>pg_backend_pid() and query like '%rivo-cancel-check%'")).await?;
    assert!(
        check["text"].as_str().unwrap().trim().ends_with('0'),
        "{check}"
    );
    Ok(())
}

#[tokio::test]
async fn explicit_write_permission_is_scoped_and_round_trips_native_values() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), true)?;
    let token = format!("rivo_{}", uuid::Uuid::new_v4().simple());
    for (kind, env) in [
        ("PostgreSQL", "POSTGRES"),
        ("MySQL", "MYSQL"),
        ("Redis", "REDIS"),
        ("MongoDB", "MONGO"),
    ] {
        let Some(id) = configure(&e, kind, env).await? else {
            continue;
        };
        let requests = match kind {
            "Redis" => vec![
                format!("SET {token} \"Ada Lovelace\" EX 60"),
                format!("GET {token}"),
                format!("DEL {token}"),
            ],
            "MongoDB" => vec![
                json!({"insert":"people","documents":[{"_id":token,"name":"Ada Lovelace"}]})
                    .to_string(),
                json!({"find":"people","filter":{"_id":token}}).to_string(),
                json!({"delete":"people","deletes":[{"q":{"_id":token},"limit":1}]}).to_string(),
            ],
            _ => vec![
                format!("create table {token}(id integer primary key, name varchar(100))"),
                format!("insert into {token} values(1,'Ada Lovelace')"),
                format!("select name from {token} where id=1"),
                format!("drop table {token}"),
            ],
        };
        let mut results = Vec::new();
        for statement in requests {
            results.push(call(&e, "execute_sql_query", query(&id, &statement)).await?);
        }
        for item in &results {
            assert!(item["errorMessage"].is_null(), "{kind} {item}");
        }
        let read = &results[results.len() - 2];
        assert!(
            read["text"].as_str().unwrap().contains("Ada Lovelace"),
            "{read}"
        );
    }
    Ok(())
}
