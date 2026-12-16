//! MySQL disallows SLEEP in column defaults. Install a trigger solely on
//! the disposable test table with a separate driver connection.
use anyhow::{Result, ensure};
use mysql_async::{Conn, OptsBuilder, prelude::Queryable};
use rivo_core::{Budget, CancellationToken};
use rivo_db_core::{Dbms, Endpoint, Request};
use rivo_db_sql::import::{self, Batch};
use std::time::Duration;
use tokio::time::{sleep, timeout};

async fn execute(wait_for_timeout: bool) -> Result<()> {
    let Ok(url) = std::env::var("RIVO_TEST_MYSQL_LOCKS") else {
        return Ok(());
    };
    let (endpoint, login) = Endpoint::parse(Dbms::MySql, &url)?;
    ensure!(
        !endpoint.tls && !endpoint.database.is_empty(),
        "Use a disposable local MySQL test database"
    );
    let options = OptsBuilder::default()
        .ip_or_hostname(&endpoint.host)
        .tcp_port(endpoint.port)
        .user(Some(login.user()))
        .pass(Some(login.password()))
        .db_name(Some(&endpoint.database))
        .prefer_socket(false);
    let mut observer = Conn::new(options.clone()).await?;
    let reader = Conn::new(options).await?;
    let name = format!("rivo_import_{}_{}", std::process::id(), observer.id());
    observer
        .query_drop(format!(
            "CREATE TABLE {name} (id INT PRIMARY KEY) ENGINE=InnoDB"
        ))
        .await?;
    let result = check(
        &mut observer,
        reader,
        &name,
        endpoint,
        login,
        wait_for_timeout,
    )
    .await;
    observer.query_drop(format!("DROP TABLE {name}")).await?;
    result
}

#[tokio::test]
async fn mysql_active_import_releases_its_lock_on_cancellation() -> Result<()> {
    execute(false).await
}
#[tokio::test]
async fn mysql_import_deadline_rolls_back_previous_rows_and_releases_lock() -> Result<()> {
    execute(true).await
}

async fn check(
    observer: &mut Conn,
    mut reader: Conn,
    name: &str,
    endpoint: Endpoint,
    login: rivo_db_core::Login,
    wait_for_timeout: bool,
) -> Result<()> {
    let trigger = format!(
        "CREATE TRIGGER {name}_wait BEFORE INSERT ON {name} \
         FOR EACH ROW SET @{name}=IF(NEW.id=2,SLEEP(12),0)"
    );
    observer.query_drop(trigger).await?;
    let cancel = CancellationToken::new();
    let request = Request {
        schema: endpoint.database.clone(),
        endpoint,
        login,
        text: "import".into(),
        read_only: false,
        budget: Budget::new(
            cancel.clone(),
            Duration::from_secs(if wait_for_timeout { 2 } else { 20 }),
        ),
    };
    let batch = Batch {
        table: name.to_string(),
        columns: vec!["id".into()],
        rows: vec![vec![Some("1".into())], vec![Some("2".into())]],
        first_line: 1,
        locked: true,
    };
    let active = tokio::spawn(import::insert(request, batch));
    let watch = format!(
        "SELECT count(*) FROM information_schema.processlist \
         WHERE id<>connection_id() AND state='User sleep' AND info LIKE '%{name}%'"
    );
    timeout(Duration::from_secs(4), async {
        loop {
            let count: Option<u64> = observer.query_first(&watch).await?;
            if count.is_some_and(|n| n > 0) {
                break;
            }
            ensure!(!active.is_finished(), "Import did not reach the second row");
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    let query = format!("SELECT COUNT(*) FROM {name}");
    let mut read = tokio::spawn(async move { reader.query_first::<u64, _>(query).await });
    let pending = timeout(Duration::from_millis(150), &mut read).await;
    if !wait_for_timeout {
        cancel.cancel();
    }
    let stopped = timeout(Duration::from_secs(4), active).await??;
    let expected = if wait_for_timeout {
        "timed out"
    } else {
        "cancel"
    };
    let msg = stopped
        .err()
        .ok_or_else(|| anyhow::anyhow!("Unexpected import success"))?
        .to_string()
        .to_lowercase();
    ensure!(msg.contains(expected), "{msg}");
    ensure!(
        pending.is_err(),
        "Another session could read the locked table"
    );
    let count = timeout(Duration::from_secs(3), read).await???;
    ensure!(count == Some(0), "Partial insert survived failed import");
    Ok(())
}
