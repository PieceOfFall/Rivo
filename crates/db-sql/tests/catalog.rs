//! Opt-in real PostgreSQL test. The supplied role must be allowed to create
//! schemas in its disposable test database. No access to production schemas.
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_db_core::{Dbms, Endpoint, Request};
use rivo_db_sql::catalog;
use std::time::Duration;
use tokio_postgres::NoTls;

#[tokio::test]
async fn concurrent_drop_during_constraint_lookup_retries_an_obsolete_oid() -> Result<()> {
    discover_while_dropping(false, true, Changes::Finite(1)).await
}

#[tokio::test]
async fn missing_constraint_definition_restarts_catalog_discovery() -> Result<()> {
    discover_while_dropping(true, true, Changes::Finite(1)).await
}

#[tokio::test]
async fn missing_index_definition_restarts_catalog_discovery() -> Result<()> {
    discover_while_dropping(true, false, Changes::Finite(1)).await
}

#[tokio::test]
async fn repeated_replacements_need_a_new_snapshot_after_each_commit() -> Result<()> {
    discover_while_dropping(false, true, Changes::Finite(4)).await
}

#[tokio::test]
async fn cancellation_interrupts_a_reader_waiting_for_its_second_snapshot() -> Result<()> {
    discover_while_dropping(false, true, Changes::CancelSecond).await
}

#[tokio::test]
async fn constant_schema_churn_stops_without_returning_partial_metadata() -> Result<()> {
    discover_while_dropping(false, true, Changes::Continuous).await
}

#[derive(Clone, Copy)]
enum Changes {
    Finite(usize),
    CancelSecond,
    Continuous,
}

async fn wait_for_lock(
    client: &tokio_postgres::Client,
    reader: &tokio::task::JoinHandle<Result<rivo_db_core::Schema>>,
) -> Result<bool> {
    tokio::time::timeout(Duration::from_secs(8), async {
        while !reader.is_finished() {
            let row = client
                .query_one(
                    "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE NOT granted
                 AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
                    &[],
                )
                .await?;
            if row.get::<_, bool>(0) {
                return Ok(true);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        Ok(false)
    })
    .await?
}

async fn discover_while_dropping(lock_first: bool, check: bool, changes: Changes) -> Result<()> {
    let Ok(url) = std::env::var("RIVO_TEST_POSTGRES_DDL") else {
        return Ok(());
    };
    let (endpoint, login) = Endpoint::parse(Dbms::Postgres, &url)?;
    ensure!(
        !endpoint.tls,
        "Use a disposable local PostgreSQL test server"
    );
    let (client, driver) = tokio_postgres::Config::new()
        .host(&endpoint.host)
        .port(endpoint.port)
        .user(login.user())
        .password(login.password())
        .dbname(&endpoint.database)
        .connect(NoTls)
        .await?;
    tokio::spawn(driver);
    let pid: i32 = client
        .query_one("SELECT pg_backend_pid()", &[])
        .await?
        .get(0);
    let schema = format!("rivo_discovery_{pid}");
    let constraint = if check { "CHECK(label <> '')" } else { "" };
    client
        .batch_execute(&format!(
            "CREATE SCHEMA {schema};
         CREATE TABLE {schema}.astable (id int PRIMARY KEY, label varchar(30) NOT NULL {constraint});
         CREATE TABLE {schema}.removed (id int PRIMARY KEY, label varchar(30) NOT NULL {constraint});"
        ))
        .await?;
    let request = Request {
        endpoint,
        login,
        schema: schema.clone(),
        text: "metadata".to_owned(),
        read_only: true,
        budget: Budget::seconds(15),
    };
    let outcome = replace(&client, request, lock_first, constraint, changes).await;
    // If the watcher itself timed out, release its lock before cleanup.
    if outcome.is_err() {
        client.batch_execute("ROLLBACK").await?;
    }
    client
        .batch_execute(&format!(
            "DROP TABLE IF EXISTS {schema}.removed;
             DROP TABLE {schema}.astable;
             DROP SCHEMA {schema};"
        ))
        .await?;
    let (overlaps, result) = outcome?;
    match changes {
        Changes::CancelSecond => {
            assert_eq!(overlaps, 2);
            assert!(
                result
                    .err()
                    .is_some_and(|e| e.to_string().contains("cancelled"))
            );
            return Ok(());
        }
        Changes::Continuous => {
            assert_eq!(overlaps, 6);
            assert!(
                result.is_err(),
                "A continually changing catalog cannot be served as a complete result"
            );
            return Ok(());
        }
        Changes::Finite(expected) => assert_eq!(overlaps, expected),
    }
    let found = result?;
    assert!(!found.objects.iter().any(|o| o.name.starts_with("removed")));
    let stable = found.objects.iter().find(|o| o.name == "astable").unwrap();
    assert_eq!(stable.fields.len(), 2);
    assert_eq!(stable.fields[1].name, "label");
    assert!(!stable.fields[1].nullable);
    assert_eq!(stable.constraints.len(), 1 + usize::from(check));
    assert_eq!(stable.indexes.len(), 1);
    Ok(())
}

async fn replace(
    client: &tokio_postgres::Client,
    request: Request,
    lock_first: bool,
    constraint: &str,
    changes: Changes,
) -> Result<(usize, Result<rivo_db_core::Schema>)> {
    let schema = request.schema.clone();
    let cancel = request.budget.cancel.clone();
    // An earlier row can block until the later one has disappeared.
    let lock = if lock_first {
        format!("LOCK TABLE {schema}.astable IN ACCESS EXCLUSIVE MODE;")
    } else {
        String::new()
    };
    let drop_table = format!("BEGIN; {lock} DROP TABLE {schema}.removed;");
    client.batch_execute(&drop_table).await?;
    let reader = tokio::spawn(async move { catalog::introspect(&request).await });
    let mut overlaps = 0;
    // Every new table has a different OID. Queue the next DROP on
    // the same connection as the COMMIT, before another reader logs in.
    while wait_for_lock(client, &reader).await? {
        overlaps += 1;
        if matches!(changes,Changes::Finite(n) if overlaps==n) || overlaps > 6 {
            break;
        }
        if matches!(changes, Changes::CancelSecond) && overlaps == 2 {
            cancel.cancel();
            // The reader must unwind while DDL is still blocking it.
            let outcome = tokio::time::timeout(Duration::from_secs(4), reader).await??;
            client.batch_execute("COMMIT").await?;
            return Ok((overlaps, outcome));
        }
        client.batch_execute(&format!(
            "CREATE TABLE {schema}.removed (id int PRIMARY KEY, label varchar(30) NOT NULL {constraint});
             COMMIT; {drop_table}"
        )).await?;
    }
    client.batch_execute("COMMIT").await?;
    Ok((overlaps, reader.await?))
}
