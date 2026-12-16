//! Disposable schema only. Verify trigger modes around a complete commit,
//! an unrecoverable server-side error, and a deadline after the first row.
use anyhow::{Result, ensure};
use rivo_core::Budget;
use rivo_db_core::{Dbms, Endpoint, Request};
use rivo_db_sql::import::{self, Batch};
use tokio_postgres::NoTls;

#[tokio::test]
async fn foreign_key_state_and_user_triggers_survive_failed_and_completed_imports() -> Result<()> {
    let Ok(url) = std::env::var("RIVO_TEST_POSTGRES_LOCKS") else {
        return Ok(());
    };
    let (endpoint, login) = Endpoint::parse(Dbms::Postgres, &url)?;
    ensure!(!endpoint.tls, "Use a disposable local PostgreSQL server");
    let (db, driver) = tokio_postgres::Config::new()
        .host(&endpoint.host)
        .port(endpoint.port)
        .user(login.user())
        .password(login.password())
        .dbname(&endpoint.database)
        .connect(NoTls)
        .await?;
    tokio::spawn(driver);
    let pid: i32 = db.query_one("select pg_backend_pid()", &[]).await?.get(0);
    let schema = format!("rivo_fk_{pid}");
    let table = "Target \"A\"";
    let target = format!(r#"{schema}."Target ""A""""#);
    db.batch_execute(&format!("CREATE SCHEMA {schema}")).await?;
    let test = check(&db, endpoint, login, schema.clone(), table, &target).await;
    db.batch_execute(&format!("DROP SCHEMA {schema} CASCADE"))
        .await?;
    test
}

async fn check(
    db: &tokio_postgres::Client,
    endpoint: Endpoint,
    login: rivo_db_core::Login,
    schema: String,
    table: &str,
    target: &str,
) -> Result<()> {
    db.batch_execute(&format!("
            CREATE TABLE {schema}.parent(id int primary key);
            CREATE TABLE {target}(id int primary key references {schema}.parent, stamp int not null default 0,
                original_path text default current_setting('search_path'));
            CREATE FUNCTION {schema}.tag() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF NEW.id=2 THEN RAISE EXCEPTION 'intentional test error'; END IF;
                IF NEW.id=3 THEN PERFORM pg_sleep(10); END IF;
                NEW.stamp=NEW.stamp+1;
                RETURN NEW;
            END $$;
            CREATE TRIGGER guard BEFORE INSERT ON {target} FOR EACH ROW EXECUTE FUNCTION {schema}.tag();
            CREATE TRIGGER inactive BEFORE INSERT ON {target} FOR EACH ROW EXECUTE FUNCTION {schema}.tag();
            ALTER TABLE {target} DISABLE TRIGGER inactive;
        ")).await?;
    let trigger: String = db
        .query_one(
            "SELECT tgname FROM pg_trigger WHERE tgrelid=to_regclass($1)
                    AND tgconstraint<>0 AND (tgtype & 4)<>0",
            &[&target],
        )
        .await?
        .try_get(0)?;
    let quoted = rivo_db_core::identifier(&trigger, '"')?;
    db.batch_execute(&format!(
        "ALTER TABLE {target} ENABLE ALWAYS TRIGGER {quoted}"
    ))
    .await?;
    let states = async || -> Result<Vec<String>> {
        Ok(db.query("SELECT tgname || ':' || tgenabled::text FROM pg_trigger WHERE tgrelid=to_regclass($1) ORDER BY tgname",&[&target])
              .await?.iter().map(|r|r.get(0)).collect())
    };
    let before = states().await?;
    ensure!(
        before.contains(&format!("{trigger}:A")) && before.contains(&"inactive:D".into()),
        "Unexpected trigger modes"
    );
    let import = async |ids: &[i32], seconds| {
        let request = Request {
            schema: schema.clone(),
            endpoint: endpoint.clone(),
            login: login.clone(),
            text: "import".into(),
            read_only: false,
            budget: Budget::seconds(seconds),
        };
        let batch = Batch {
            table: table.into(),
            columns: vec!["id".into()],
            rows: ids.iter().map(|n| vec![Some(n.to_string())]).collect(),
            first_line: 1,
            locked: true,
        };
        import::insert(request, batch).await
    };
    for (id, seconds) in [(2, 15), (3, 2)] {
        let stopped =
            tokio::time::timeout(std::time::Duration::from_secs(5), import(&[1, id], seconds))
                .await?;
        ensure!(stopped.is_err(), "A failed import must not commit");
        ensure!(
            states().await? == before,
            "Trigger state changed after rollback"
        );
        let count: i64 = db
            .query_one(&format!("SELECT count(*) FROM {target}"), &[])
            .await?
            .get(0);
        ensure!(count == 0, "Import committed its first row");
    }
    let success = import(&[4], 15).await?;
    ensure!(
        success.inserted == 1 && success.failures.is_empty(),
        "Bulk insert failed"
    );
    ensure!(
        states().await? == before,
        "Trigger state changed after commit"
    );
    let stamp: i32 = db
        .query_one(&format!("SELECT stamp FROM {target} WHERE id=4"), &[])
        .await?
        .get(0);
    ensure!(stamp == 1, "Expected exactly the active trigger to fire");
    let preserved: bool = db
        .query_one(
            &format!(
                "SELECT original_path=current_setting('search_path') FROM {target} WHERE id=4"
            ),
            &[],
        )
        .await?
        .get(0);
    ensure!(
        preserved,
        "Import changed the search path for column defaults"
    );
    let err = db
        .execute(&format!("INSERT INTO {target}(id) VALUES(5)"), &[])
        .await
        .expect_err("Expected FK enforcement");
    ensure!(
        err.code().is_some_and(|c| c.code() == "23503"),
        "Unexpected failure"
    );
    Ok(())
}
