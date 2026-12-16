//! Prove that a reader is actually blocked, cancellation stops the running
//! statement, the insert rolls back and the next session enforces its FK.
use super::*;
use rivo_core::CancellationToken;
use tokio::time::{sleep, timeout};

async fn blocked_import(target: &Destination, e: &Arc<Engine>, root: &Path) -> Result<()> {
    let id = &target.id;
    let name = target.name();
    // The slow database statement gives a second session time to observe
    // the lock. Neither driver receives a user-supplied cancellation ID.
    let prepare =
        format!("ALTER TABLE {name} ADD COLUMN marker boolean DEFAULT (pg_sleep(12) IS NULL)");
    let observer = format!(
        "SELECT count(*) AS n FROM pg_locks WHERE relation='{name}'::regclass AND mode='AccessExclusiveLock' AND granted"
    );
    let ddl = call(e, "execute_sql_query", query(id, &prepare)).await?;
    ensure!(ddl["errorMessage"].is_null(), "{ddl}");
    call(
        e,
        "introspect_schema",
        json!({"connectionId":id,"databaseName":target.database,"schemaName":target.schema}),
    )
    .await?;
    let rs = sample(e, root, "code,title,note\n1,sleep,x\n").await?;
    let args = target.request(&rs, true);
    let token = CancellationToken::new();
    let cancel = token.clone();
    let service = e.clone();
    let active = tokio::spawn(async move { service.call("import_data", args, cancel).await });
    let observed = timeout(Duration::from_secs(4), async {
        while !active.is_finished() {
            let rows = command(e, id, &observer).await?;
            if rows["text"].as_str().is_some_and(|s| !s.ends_with("\n0")) {
                return Ok::<bool, anyhow::Error>(true);
            }
            sleep(Duration::from_millis(20)).await;
        }
        Ok(false)
    })
    .await;
    let reader = e.clone();
    let lookup = format!("SELECT count(*) AS n FROM {name}");
    let connection = id.to_string();
    let mut read = tokio::spawn(async move { command(&reader, &connection, &lookup).await });
    let pending = timeout(Duration::from_millis(150), &mut read).await;
    token.cancel();
    let stopped = timeout(Duration::from_secs(3), active).await??;
    let error = stopped.expect_err("import completed before cancellation");
    ensure!(
        error.to_string().to_lowercase().contains("cancel"),
        "{error}"
    );
    ensure!(observed??, "No running import detected");
    ensure!(pending.is_err(), "Target was not locked for the import");
    let table = timeout(Duration::from_secs(3), read).await???;
    ensure!(table["text"] == "n\n0", "{table}");
    command(
        e,
        id,
        &format!("ALTER TABLE {name} ALTER COLUMN marker DROP DEFAULT"),
    )
    .await?;
    // DDL invalidates the old snapshot, including the default we just removed.
    call(
        e,
        "introspect_schema",
        json!({"connectionId":id,"databaseName":target.database,"schemaName":target.schema}),
    )
    .await?;
    let normal = call(e, "import_data", target.request(&rs, false)).await?;
    ensure!(
        normal["rowsInserted"] == 0 && normal["rowsFailed"] == 1,
        "{normal}"
    );
    Ok(())
}

#[tokio::test]
async fn postgres_active_import_releases_its_lock_on_cancellation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = open(dir.path(), true)?;
    let Some(target) = Destination::create(&e, true).await? else {
        return Ok(());
    };
    let checked = blocked_import(&target, &e, dir.path()).await;
    target.drop_tables(&e).await?;
    checked
}
