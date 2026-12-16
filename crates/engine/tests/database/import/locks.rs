//! Use only disposable test tables in the configured integration databases.
mod cancel;
use super::*;
use anyhow::ensure;
use std::time::Duration;

struct Destination {
    id: String,
    database: &'static str,
    schema: &'static str,
    table: String,
}

impl Destination {
    async fn create(e: &Arc<Engine>, postgres: bool) -> Result<Option<Self>> {
        let (name, env, database, schema) = if postgres {
            ("PostgreSQL", "POSTGRES_LOCKS", "rivolab", "demo")
        } else {
            ("MySQL", "MYSQL_LOCKS", "", "rivolab")
        };
        let Some(id) = configure(e, name, env).await? else {
            return Ok(None);
        };
        let table = format!("rivo_lock_{}", uuid::Uuid::new_v4().simple());
        let full = format!("{schema}.{table}");
        command(
            e,
            &id,
            &format!("create table {full}_p(id integer primary key)"),
        )
        .await?;
        let child = format!(
            "create table {full}(id integer primary key, name varchar(20) not null, \
             foreign key (id) references {full}_p(id))"
        );
        command(e, &id, &child).await?;
        call(
            e,
            "introspect_schema",
            json!({"connectionId":id,"databaseName":database,"schemaName":schema}),
        )
        .await?;
        Ok(Some(Self {
            id,
            database,
            schema,
            table,
        }))
    }
    fn name(&self) -> String {
        format!("{}.{}", self.schema, self.table)
    }
    fn request(&self, rs: &Value, lock: bool) -> Value {
        let mut args = mapping(&self.id, self.database, self.schema, &self.table, rs);
        if lock {
            args["options"] =
                json!({"insertInconvertibleAsNull":false,"disableConstraintsAndLockTable":true});
        }
        args
    }
    async fn drop_tables(&self, e: &Arc<Engine>) -> Result<()> {
        let table = self.name();
        command(e, &self.id, &format!("drop table {table}")).await?;
        command(e, &self.id, &format!("drop table {table}_p")).await?;
        Ok(())
    }

    async fn verify(&self, e: &Arc<Engine>, root: &Path) -> Result<()> {
        let table = self.name();
        let rs = sample(e, root, "code,title,note\n1,first,x\n1,duplicate,x\n").await?;
        let default = call(e, "import_data", self.request(&rs, false)).await?;
        ensure!(
            default["rowsInserted"] == 0 && default["rowsFailed"] == 2,
            "{default}"
        );
        let bad = sample(e, root, "code,title,note\n2,after,x\n").await?;
        let mut missing = self.request(&bad, true);
        missing["columnMappings"][0]["targetColumn"] = json!("unknown");
        ensure!(
            call(e, "import_data", missing).await.is_err(),
            "Invalid mapping was accepted"
        );
        let locked = call(e, "import_data", self.request(&rs, true)).await?;
        ensure!(
            locked["rowsInserted"] == 1 && locked["rowsFailed"] == 1,
            "{locked}"
        );
        ensure!(
            locked["warnings"]
                .to_string()
                .to_ascii_lowercase()
                .contains("foreign key"),
            "{locked}"
        );
        let normal = call(e, "import_data", self.request(&bad, false)).await?;
        ensure!(
            normal["rowsInserted"] == 0 && normal["rowsFailed"] == 1,
            "{normal}"
        );
        let rows = command(e, &self.id, &format!("select id,name from {table}")).await?;
        ensure!(rows["text"] == "id,name\n1,first", "{rows}");
        Ok(())
    }
}

async fn check(postgres: bool) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let e = open(dir.path(), true)?;
    let Some(target) = Destination::create(&e, postgres).await? else {
        return Ok(());
    };
    let checked =
        tokio::time::timeout(Duration::from_secs(10), target.verify(&e, dir.path())).await;
    target.drop_tables(&e).await?;
    checked?
}

#[tokio::test]
async fn postgres_table_lock_and_foreign_key_bypass_are_opt_in_and_temporary() -> Result<()> {
    check(true).await
}

#[tokio::test]
async fn mysql_table_lock_and_foreign_key_bypass_are_opt_in_and_temporary() -> Result<()> {
    check(false).await
}

#[tokio::test]
async fn locked_import_requires_write_permission_and_a_writable_connection() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path().join(".idea");
    fs::create_dir(&dir)?;
    let id = uuid::Uuid::new_v4().to_string();
    fs::write(
        dir.join("dataSources.xml"),
        format!(
            r#"<project><component name="DataSourceManagerImpl">
        <data-source name="readonly" uuid="{id}" read-only="true">
          <jdbc-url>jdbc:postgresql://127.0.0.1:1/sample</jdbc-url>
        </data-source></component></project>"#
        ),
    )?;
    let mut args = mapping(&id, "sample", "public", "never_open", &json!("unknown"));
    args["options"] =
        json!({"insertInconvertibleAsNull":false,"disableConstraintsAndLockTable":true});
    for (write, msg) in [(false, "--allow-database-write"), (true, "read-only")] {
        let e = open(root.path(), write)?;
        let err = call(&e, "import_data", args.clone()).await.unwrap_err();
        assert!(err.to_string().contains(msg), "{err}");
    }
    Ok(())
}

#[tokio::test]
async fn mysql_rejects_nontransactional_targets_before_inserting_rows() -> Result<()> {
    let root = tempfile::tempdir()?;
    let e = open(root.path(), true)?;
    let Some(id) = configure(&e, "MySQL", "MYSQL_LOCKS").await? else {
        return Ok(());
    };
    let table = format!("rivo_non_tx_{}", uuid::Uuid::new_v4().simple());
    let target = Destination {
        id,
        database: "",
        schema: "rivolab",
        table,
    };
    let full = target.name();
    let ddl = format!("CREATE TABLE {full} (id INT PRIMARY KEY, name VARCHAR(20)) ENGINE=MyISAM");
    command(&e, &target.id, &ddl).await?;
    let verify = async {
        call(
            &e,
            "introspect_schema",
            json!({
                "connectionId": target.id, "databaseName":"", "schemaName":target.schema
            }),
        )
        .await?;
        let rs = sample(&e, root.path(), "code,title,note\n1,first,x\n").await?;
        for lock in [false, true] {
            let err = call(&e, "import_data", target.request(&rs, lock))
                .await
                .expect_err("Nontransactional storage engine must be rejected");
            ensure!(err.to_string().contains("InnoDB"), "{err}");
        }
        let rows = command(&e, &target.id, &format!("SELECT count(*) AS n FROM {full}")).await?;
        ensure!(rows["text"] == "n\n0", "{rows}");
        Ok::<_, anyhow::Error>(())
    }
    .await;
    command(&e, &target.id, &format!("DROP TABLE {full}")).await?;
    verify
}
