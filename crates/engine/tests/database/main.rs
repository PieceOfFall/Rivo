//! Public connection lifecycle, independent of any locally installed database.
use anyhow::Result;
use rivo_engine::{Config, Engine, Profile};
use serde_json::{Value, json};
use std::sync::Arc;

fn open(path: &std::path::Path, write: bool) -> Result<Arc<Engine>> {
    Engine::new(
        &[path.to_owned()],
        Config {
            profile: Profile::Development,
            database_write: write,
            ..Default::default()
        },
    )
}

async fn call(e: &Arc<Engine>, tool: &str, args: Value) -> Result<Value> {
    e.call(tool, args, Default::default()).await
}

#[tokio::test]
async fn connections_follow_idea_names_and_keep_credentials_out_of_catalogs() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let e = open(tmp.path(), false)?;
    assert_eq!(
        call(&e, "list_database_connections", json!({})).await?,
        json!({"connections":[]})
    );
    let mut ids = Vec::new();
    for (name, url) in [
        ("PostgreSQL", "jdbc:postgresql://127.0.0.1:5432/lab"),
        ("MySQL", "jdbc:mysql://localhost:3306/demo"),
        ("Oracle", "jdbc:oracle:thin:@//[::1]:1521/service"),
        ("MongoDB", "mongodb://localhost:27017/demo"),
        ("Redis", "jdbc:redis://127.0.0.1:6379/0"),
    ] {
        let config = json!({"name":name,"dbms":name,"url":format!("{url}?user=alice&password=do-not-cache"),"needToCheckDs":false});
        let item = call(&e, "create_database_connection", config.clone()).await?;
        let id = item["connectionInfo"]
            .as_str()
            .unwrap()
            .strip_prefix("ConnectionId: ")
            .unwrap();
        assert_eq!(id.len(), 36);
        assert_eq!(item["hasProblems"], "UNSURE");
        assert_eq!(
            item["summary"],
            "Connection test was skipped (needToCheckDs=false). Run `test_database_connection` if you want to verify this connection."
        );
        let failure = call(&e, "create_database_connection", config)
            .await
            .unwrap_err();
        assert_eq!(
            failure.to_string(),
            format!("Datasource with name '{name}' already exists")
        );
        let list = call(&e, "list_database_connections", json!({})).await?;
        assert_eq!(
            list["connections"][ids.len()],
            json!({"id":id,"name":name,"driverName":name,"dbms":name,"jdbcUrl":url,"isDDL":false,"readOnly":true})
        );
        ids.push(id.to_string());
    }
    let before = call(&e, "list_database_connections", json!({})).await?;
    assert!(!before.to_string().contains("do-not-cache"));
    let other = open(tmp.path(), false)?;
    assert_eq!(
        before,
        call(&other, "list_database_connections", json!({})).await?
    );
    let sid = "jdbc:oracle:thin:@localhost:1521:ORCL";
    call(
        &other,
        "edit_database_connection",
        json!({"connectionId":ids[2],"dbms":"Oracle","url":sid,"needToCheckDs":false}),
    )
    .await?;
    let after = call(&e, "list_database_connections", json!({})).await?;
    assert_eq!(after["connections"][2]["name"], "Oracle");
    assert_eq!(after["connections"][2]["jdbcUrl"], sid);
    assert_eq!(after["connections"][2]["id"], ids[2]);
    let outside = tempfile::tempdir()?;
    assert_eq!(
        call(
            &open(outside.path(), true)?,
            "list_database_connections",
            json!({})
        )
        .await?,
        json!({"connections":[]})
    );
    assert_eq!(std::fs::read_dir(tmp.path())?.count(), 0);
    Ok(())
}

#[tokio::test]
async fn endpoints_are_typed_and_scope_checked_before_any_io() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let view = Engine::new(&[tmp.path().into()], Default::default())?;
    for name in [
        "create_database_connection",
        "edit_database_connection",
        "test_database_connection",
        "execute_sql_query",
        "import_data",
    ] {
        assert!(!view.exposed(name));
    }
    let dev = open(tmp.path(), false)?;
    for (kind, url) in [
        ("Other", "jdbc:other://localhost:7777"),
        ("MySQL", "jdbc:postgresql://localhost:3000/demo"),
        ("MongoDB", "file:///tmp/test"),
        ("PostgreSQL", "jdbc:postgresql://localhost/demo"),
        ("Redis", "redis://127.0.0.1:6379/not-number"),
        ("Oracle", "jdbc:oracle:thin:@//host:1521/test?ntslm=no"),
        (
            "PostgreSQL",
            "jdbc:postgresql://host:5432/db?socketFactory=x&password=neverprint",
        ),
    ] {
        let err = call(
            &dev,
            "create_database_connection",
            json!({"name":"x","dbms":kind,"url":url,"needToCheckDs":false}),
        )
        .await
        .unwrap_err();
        assert!(!err.to_string().contains("neverprint"));
    }
    assert_eq!(
        call(&dev, "list_database_connections", json!({})).await?,
        json!({"connections":[]})
    );
    let err = call(&dev, "test_database_connection", json!({"id":"missing"}))
        .await
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Couldn't find connection with specified id"
    );
    Ok(())
}

#[tokio::test]
async fn connection_diagnostic_requests_a_real_handshake() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let e = open(tmp.path(), false)?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    let bad=call(&e,"create_database_connection",json!({"name":"closed","dbms":"PostgreSQL","url":format!("jdbc:postgresql://127.0.0.1:{port}/test?user=temp&password=secret-not-in-message"),"needToCheckDs":true})).await?;
    assert_eq!(bad["hasProblems"], "YES");
    assert!(!bad.to_string().contains("secret-not-in-message"));
    assert!(
        bad["summary"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("refused"),
        "{bad}"
    );
    let list = call(&e, "list_database_connections", json!({})).await?;
    let retest = call(
        &e,
        "test_database_connection",
        json!({"id":list["connections"][0]["id"]}),
    )
    .await?;
    assert_eq!(retest["hasProblems"], "YES");
    Ok(())
}

#[tokio::test]
async fn idea_configuration_is_discovered_without_executing_drivers_or_persisting_secrets()
-> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join(".idea/dataSources.xml");
    std::fs::create_dir(path.parent().unwrap())?;
    let xml = r#"<project><component name="DataSourceManagerImpl">
      <data-source name="example" uuid="152ed138-ed8f-401a-b100-e14ce3b72124" read-only="true">
        <driver-ref>postgresql</driver-ref>
        <jdbc-url>jdbc:postgresql://localhost:5432/sample?user=local&amp;password=hidden</jdbc-url>
      </data-source>
      <data-source name="unsupported"><jdbc-url>file:///tmp/file</jdbc-url></data-source>
    </component></project>"#;
    std::fs::write(&path, xml)?;
    let e = open(tmp.path(), true)?;
    let list = call(&e, "list_database_connections", json!({})).await?;
    assert_eq!(list["connections"].as_array().unwrap().len(), 1);
    assert_eq!(
        list["connections"][0]["jdbcUrl"],
        "jdbc:postgresql://localhost:5432/sample"
    );
    assert_eq!(list["connections"][0]["readOnly"], true);
    assert_eq!(std::fs::read_to_string(path)?, xml);
    Ok(())
}

#[tokio::test]
async fn native_drivers_report_an_authenticated_server_version() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let e = open(tmp.path(), false)?;
    for (dbms, var) in [
        ("PostgreSQL", "POSTGRES"),
        ("Redis", "REDIS"),
        ("MySQL", "MYSQL"),
        ("MongoDB", "MONGO"),
        ("Oracle", "ORACLE"),
    ] {
        let Ok(url) = std::env::var(format!("RIVO_TEST_{var}")) else {
            continue;
        };
        let diag = call(
            &e,
            "create_database_connection",
            json!({"name":dbms,"dbms":dbms,"url":url,"needToCheckDs":true}),
        )
        .await?;
        assert_eq!(diag["hasProblems"], "NO", "{dbms} {diag}");
        assert!(diag["summary"].as_str().unwrap().contains(dbms));
        let id = diag["connectionInfo"]
            .as_str()
            .unwrap()
            .strip_prefix("ConnectionId: ")
            .unwrap();
        let second = call(&e, "test_database_connection", json!({"id":id})).await?;
        assert_eq!(second["hasProblems"], "NO", "{dbms} {second}");
    }
    Ok(())
}
async fn configure(e: &Arc<Engine>, kind: &str, env: &str) -> Result<Option<String>> {
    let Ok(url) = std::env::var(format!("RIVO_TEST_{env}")) else {
        return Ok(None);
    };
    let diag = call(
        e,
        "create_database_connection",
        json!({"name":kind,"dbms":kind,"url":url,"needToCheckDs":false}),
    )
    .await?;
    Ok(Some(
        diag["connectionInfo"]
            .as_str()
            .unwrap()
            .strip_prefix("ConnectionId: ")
            .unwrap()
            .to_owned(),
    ))
}

fn query(id: &str, text: &str) -> Value {
    json!({"connectionId":id,"databaseName":"","schemaName":"","queryText":text})
}

mod cross;
mod exchange;
mod import;
mod metadata;
mod oracle;
mod queries;
mod sources;

async fn command(e: &Arc<Engine>, id: &str, sql: &str) -> Result<Value> {
    let r = call(e, "execute_sql_query", query(id, sql)).await?;
    anyhow::ensure!(r["errorMessage"].is_null(), "{r}");
    Ok(r)
}
